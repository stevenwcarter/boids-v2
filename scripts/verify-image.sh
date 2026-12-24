#!/usr/bin/env bash
# Builds the Docker image, starts it on an unused port, and asserts the
# properties this project's docs otherwise guard only with prose:
#
#   - the wasm and js ship gzip-only inside the image, index.html ships both
#     plain and gzipped (see CLAUDE.md invariant 16);
#   - the link builder is served at /builder.html as text/html, with its
#     parameter table, and also ships both plain and gzipped;
#   - gzip_static/gunzip actually work: a gzip-accepting client gets a
#     compressed, Vary-tagged response, a client that cannot gets the full
#     file anyway, decompressed on the fly;
#   - `try_files` has not been reintroduced into web/default.conf's
#     `location /` -- if it had been, the "client that cannot accept gzip"
#     request above 404s instead of falling through to gzip_static/gunzip,
#     which is exactly the bug this project hit once already;
#   - the decompressed body served is byte-for-byte the same size as
#     gunzipping the .gz file actually shipped in the image, not a truncated
#     or mislabelled copy;
#   - a missing path still 404s;
#   - the final image is under the 30 MB uncompressed budget (see README's
#     "Size" section), measured via `docker export`, not the
#     storage-driver-dependent `docker image inspect --format '{{.Size}}'`.
#
# Exits non-zero on the first failed assertion. Leaves no container running
# either way.
#
# Usage: scripts/verify-image.sh [image-tag]
#
# With VERIFY_SKIP_BUILD=1 the build step is skipped and the named image-tag
# must already exist locally. CI uses this to verify the exact image buildx
# just produced before pushing it, instead of building a second copy.

set -euo pipefail

image_tag="${1:-boids-verify:$$}"
container_name="boids-verify-$$"
size_budget_bytes=$((30 * 1024 * 1024))

cleanup() {
    docker rm -f "$container_name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

ok() {
    echo "ok: $*"
}

if [ "${VERIFY_SKIP_BUILD:-0}" = 1 ]; then
    [ $# -ge 1 ] || fail "VERIFY_SKIP_BUILD=1 needs an explicit image tag"
    docker image inspect "$image_tag" >/dev/null 2>&1 \
        || fail "VERIFY_SKIP_BUILD=1 but image $image_tag does not exist locally"
    echo "==> Verifying prebuilt $image_tag"
else
    echo "==> Building $image_tag"
    docker build -t "$image_tag" "$(dirname "$0")/.."
fi

echo "==> Starting container on an unused host port"
docker run -d --rm --name "$container_name" -p 127.0.0.1::80 "$image_tag" >/dev/null
host_port="$(docker port "$container_name" 80/tcp | head -1 | awk -F: '{print $NF}')"
[ -n "$host_port" ] || fail "could not determine the host port docker assigned"
base_url="http://127.0.0.1:${host_port}"

echo "==> Waiting for nginx to accept connections on ${base_url}"
ready=0
for _ in $(seq 1 30); do
    if curl -sf -o /dev/null "${base_url}/"; then
        ready=1
        break
    fi
    sleep 0.5
done
[ "$ready" -eq 1 ] || fail "container never became reachable at ${base_url}"

# --- / : plain HTML, present in both plain and gzipped form -----------------

index_headers="$(curl -sI "${base_url}/")"
echo "$index_headers" | grep -q '^HTTP/1.1 200' || fail "GET / did not return 200"
echo "$index_headers" | grep -qi '^Content-Type: text/html' || fail "GET / is missing text/html"
ok "GET / -> 200 text/html"

docker exec "$container_name" test -f /usr/share/nginx/html/index.html \
    || fail "index.html (plain) is missing from the image"
docker exec "$container_name" test -f /usr/share/nginx/html/index.html.gz \
    || fail "index.html.gz is missing from the image"
ok "index.html ships both plain and gzipped"

# --- /builder.html : the link builder, plain and gzipped --------------------

builder_headers="$(curl -sI "${base_url}/builder.html")"
echo "$builder_headers" | grep -q '^HTTP/1.1 200' || fail "GET /builder.html did not return 200"
echo "$builder_headers" | grep -qi '^Content-Type: text/html' \
    || fail "GET /builder.html is missing text/html"
ok "GET /builder.html -> 200 text/html"

docker exec "$container_name" test -f /usr/share/nginx/html/builder.html \
    || fail "builder.html (plain) is missing from the image"
docker exec "$container_name" test -f /usr/share/nginx/html/builder.html.gz \
    || fail "builder.html.gz is missing from the image"
ok "builder.html ships both plain and gzipped"

# Read the whole body before matching: `curl | grep -q` under pipefail can
# fail spuriously when grep exits early and curl takes a SIGPIPE.
builder_body="$(curl -s "${base_url}/builder.html")"
[[ "$builder_body" == *'id="param-table"'* ]] \
    || fail "served builder.html does not contain id=\"param-table\""
ok "served builder.html contains the parameter table"

# --- wasm/js: gzip-only in the image, no plain sibling ----------------------

for asset in boid_flocking_v2_bg.wasm boid_flocking_v2.js; do
    if docker exec "$container_name" test -e "/usr/share/nginx/html/${asset}"; then
        fail "${asset} ships a plain copy in the image; it must be gzip-only"
    fi
    docker exec "$container_name" test -f "/usr/share/nginx/html/${asset}.gz" \
        || fail "${asset}.gz is missing from the image"
done
ok "wasm and js ship gzip-only (no plain sibling) in the image"

# --- gzip_static + gunzip + gzip_vary ---------------------------------------

wasm_path="/boid_flocking_v2_bg.wasm"

gzip_headers="$(curl -sI -H 'Accept-Encoding: gzip' "${base_url}${wasm_path}")"
echo "$gzip_headers" | grep -qi '^Content-Encoding: gzip' \
    || fail "wasm with Accept-Encoding: gzip did not come back gzip-encoded"
echo "$gzip_headers" | grep -qi '^Content-Type: application/wasm' \
    || fail "wasm response is missing the application/wasm content type"
echo "$gzip_headers" | grep -qi '^Vary:.*Accept-Encoding' \
    || fail "wasm response is missing 'Vary: Accept-Encoding' (gzip_vary)"
ok "gzip-accepting client gets a gzip, Vary-tagged response"

# A client that cannot accept gzip must still get a full 200, not a 404. If
# `try_files $uri $uri/ =404;` were ever reintroduced into that location
# block, this exact request would 404 instead (it stats the plain $uri before
# gzip_static/gunzip get a chance to substitute the .gz) -- this is the
# regression guard for that invariant.
plain_headers="$(curl -sI "${base_url}${wasm_path}")"
echo "$plain_headers" | grep -q '^HTTP/1.1 200' \
    || fail "wasm without Accept-Encoding did not return 200 -- has try_files been reintroduced into web/default.conf?"
echo "$plain_headers" | grep -qi '^Content-Encoding' \
    && fail "wasm without Accept-Encoding still carries a Content-Encoding header"
ok "gzip-incapable client still gets 200 (no try_files 404), no Content-Encoding"

# The decompressed body must match gunzipping the .gz actually shipped in the
# image, byte for byte -- not a hardcoded size (which would go stale the
# moment the crate's code, and hence the compiled wasm, changes) but the
# authoritative source for what "correct" means on this exact build. This is
# what would catch `gunzip on` silently handing back the still-compressed
# bytes mislabelled as plain (200, no Content-Encoding, but ~5 MB instead of
# the real size).
authoritative_size="$(docker exec "$container_name" sh -c \
    "gunzip -c /usr/share/nginx/html${wasm_path}.gz | wc -c")"
served_size="$(curl -s "${base_url}${wasm_path}" | wc -c)"
[ "$authoritative_size" -eq "$served_size" ] \
    || fail "decompressed wasm body is ${served_size} bytes, expected ${authoritative_size} (gunzip of the shipped .gz)"
[ "$authoritative_size" -gt 1000000 ] \
    || fail "decompressed wasm size (${authoritative_size} bytes) looks implausibly small"
ok "decompressed wasm body is the full ${served_size} bytes, matching gunzip of the shipped .gz"

# --- missing path still 404s ------------------------------------------------

missing_status="$(curl -s -o /dev/null -w '%{http_code}' "${base_url}/nope")"
[ "$missing_status" -eq 404 ] || fail "GET /nope returned ${missing_status}, expected 404"
ok "GET /nope -> 404"

# --- image size budget ------------------------------------------------------

image_bytes="$(docker export "$container_name" | wc -c)"
[ "$image_bytes" -lt "$size_budget_bytes" ] \
    || fail "image is ${image_bytes} bytes uncompressed, over the ${size_budget_bytes}-byte (30 MB) budget"
ok "image is ${image_bytes} bytes uncompressed (< 30 MB budget)"

echo "==> All checks passed."
