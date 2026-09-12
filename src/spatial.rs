//! A uniform bucket grid for neighbour queries.
//!
//! Deliberately free of Bevy ECS types so it can be unit-tested as plain data.

use bevy::ecs::entity::Entity;
use bevy::math::Vec2;

/// A snapshot of the state a neighbour needs from another boid.
///
/// The grid stores copies rather than being queried alongside the ECS. That is
/// what lets the steering pass be a `par_iter_mut`: each boid mutates only its
/// own `Velocity` while reading an immutable `&SpatialGrid`, so there is no
/// aliasing between a mutable query and reads of other entities.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agent {
    pub entity: Entity,
    pub pos: Vec2,
    pub vel: Vec2,
}

/// A uniform bucket grid over a world centred on the origin.
#[derive(Debug)]
pub struct SpatialGrid {
    cell_size: f32,
    bounds: Vec2,
    cols: usize,
    rows: usize,
    cells: Vec<Vec<Agent>>,
    len: usize,
}

impl SpatialGrid {
    /// Build a grid sized for `bounds` with cells large enough that a 3x3 scan
    /// around any point covers everything within `perception_radius`.
    ///
    /// `cell_size` is *derived*, never supplied, so the invariant the candidate
    /// scan depends on cannot be violated by a caller.
    pub fn new(bounds: Vec2, perception_radius: f32) -> Self {
        let bounds = Vec2::new(bounds.x.max(1.0), bounds.y.max(1.0));
        let cell_size = perception_radius.max(1.0);
        let cols = (bounds.x / cell_size).ceil().max(1.0) as usize;
        let rows = (bounds.y / cell_size).ceil().max(1.0) as usize;
        Self {
            cell_size,
            bounds,
            cols,
            rows,
            cells: vec![Vec::new(); cols * rows],
            len: 0,
        }
    }

    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    pub fn bounds(&self) -> Vec2 {
        self.bounds
    }

    /// `(cols, rows)`.
    pub fn dims(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Empty every cell while keeping its allocation, so a steady-state tick
    /// performs no allocation at all.
    pub fn clear(&mut self) {
        for cell in &mut self.cells {
            cell.clear();
        }
        self.len = 0;
    }

    /// Sum of every cell's capacity. Test helper for the no-realloc guarantee.
    #[cfg(test)]
    pub(crate) fn total_cell_capacity(&self) -> usize {
        self.cells.iter().map(Vec::capacity).sum()
    }

    /// Column/row for a world position, clamped so out-of-bounds agents land
    /// in the nearest edge cell rather than being dropped.
    fn cell_of(&self, pos: Vec2) -> (usize, usize) {
        let local = pos + self.bounds / 2.0;
        let col = (local.x / self.cell_size).floor();
        let row = (local.y / self.cell_size).floor();
        let col = (col.max(0.0) as usize).min(self.cols - 1);
        let row = (row.max(0.0) as usize).min(self.rows - 1);
        (col, row)
    }

    pub fn insert(&mut self, agent: Agent) {
        let (col, row) = self.cell_of(agent.pos);
        self.cells[row * self.cols + col].push(agent);
        self.len += 1;
    }

    /// Visit every agent in the 3x3 block of cells around `pos`.
    ///
    /// Yields agents beyond `perception_radius` as well — callers must filter
    /// by actual distance. It never *misses* one, which is the property the
    /// grid-vs-naive test pins.
    pub fn for_each_candidate(&self, pos: Vec2, mut f: impl FnMut(&Agent)) {
        let (col, row) = self.cell_of(pos);
        let col_lo = col.saturating_sub(1);
        let col_hi = (col + 1).min(self.cols - 1);
        let row_lo = row.saturating_sub(1);
        let row_hi = (row + 1).min(self.rows - 1);

        for r in row_lo..=row_hi {
            for c in col_lo..=col_hi {
                for agent in &self.cells[r * self.cols + c] {
                    f(agent);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Vec2;
    use rand::{RngExt, SeedableRng};
    use rand_chacha::ChaCha8Rng;

    const BOUNDS: Vec2 = Vec2::new(400.0, 300.0);

    fn agent(index: u32, pos: Vec2) -> Agent {
        Agent {
            entity: Entity::from_raw_u32(index).unwrap(),
            pos,
            vel: Vec2::ZERO,
        }
    }

    /// The oracle. Exists only to prove the grid finds the same set.
    fn naive_neighbors(agents: &[Agent], pos: Vec2, radius: f32) -> Vec<Entity> {
        let mut found: Vec<Entity> = agents
            .iter()
            .filter(|a| a.pos.distance(pos) <= radius)
            .map(|a| a.entity)
            .collect();
        found.sort();
        found
    }

    fn grid_neighbors(grid: &SpatialGrid, pos: Vec2, radius: f32) -> Vec<Entity> {
        let mut found = Vec::new();
        grid.for_each_candidate(pos, |a| {
            if a.pos.distance(pos) <= radius {
                found.push(a.entity);
            }
        });
        found.sort();
        found
    }

    #[test]
    fn cell_size_is_at_least_the_perception_radius() {
        // The 3x3 scan is only complete when this holds. See the property test.
        for radius in [1.0_f32, 7.5, 45.0, 120.0] {
            let grid = SpatialGrid::new(BOUNDS, radius);
            assert!(
                grid.cell_size() >= radius,
                "cell_size {} < perception radius {radius}",
                grid.cell_size()
            );
        }
    }

    #[test]
    fn insert_then_len_counts_agents() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        assert!(grid.is_empty());
        grid.insert(agent(1, Vec2::ZERO));
        grid.insert(agent(2, Vec2::new(10.0, 10.0)));
        assert_eq!(grid.len(), 2);
    }

    #[test]
    fn clear_empties_without_shrinking_capacity() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        for i in 0..50 {
            grid.insert(agent(i, Vec2::new(i as f32, 0.0)));
        }
        let capacity_before = grid.total_cell_capacity();
        grid.clear();
        assert_eq!(grid.len(), 0);
        assert_eq!(
            grid.total_cell_capacity(),
            capacity_before,
            "clear() must reuse allocations so a steady-state tick does not allocate"
        );
    }

    #[test]
    fn finds_an_agent_at_the_same_position() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        grid.insert(agent(1, Vec2::new(5.0, 5.0)));
        assert_eq!(
            grid_neighbors(&grid, Vec2::new(5.0, 5.0), 50.0),
            vec![Entity::from_raw_u32(1).unwrap()]
        );
    }

    #[test]
    fn finds_neighbors_across_a_cell_boundary() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        let size = grid.cell_size();
        // Straddle a boundary: one just below, one just above.
        let a = Vec2::new(-BOUNDS.x / 2.0 + size - 0.5, 0.0);
        let b = Vec2::new(-BOUNDS.x / 2.0 + size + 0.5, 0.0);
        grid.insert(agent(1, a));
        grid.insert(agent(2, b));
        let found = grid_neighbors(&grid, a, 50.0);
        assert_eq!(found.len(), 2, "boundary-straddling neighbour was missed");
    }

    #[test]
    fn agents_outside_bounds_are_clamped_into_edge_cells_not_dropped() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        let far = Vec2::new(BOUNDS.x * 10.0, -BOUNDS.y * 10.0);
        grid.insert(agent(1, far));
        assert_eq!(grid.len(), 1);
        assert_eq!(
            grid_neighbors(&grid, far, 50.0),
            vec![Entity::from_raw_u32(1).unwrap()],
            "an out-of-bounds agent must still be findable near itself"
        );
    }

    /// The test above probes at the same out-of-bounds point as the inserted
    /// agent, so it only proves `cell_of` is deterministic. Probing from a
    /// point strictly inside bounds actually exercises whether the clamp
    /// lands the agent in a cell an in-bounds query can reach.
    #[test]
    fn out_of_bounds_agent_is_found_by_an_in_bounds_probe() {
        let bounds = Vec2::new(400.0, 300.0);
        let mut grid = SpatialGrid::new(bounds, 50.0);
        let outside = Vec2::new(-201.0, 0.0);
        grid.insert(agent(1, outside));

        let probe = Vec2::new(-195.0, 0.0);
        assert_eq!(
            grid_neighbors(&grid, probe, 50.0),
            vec![Entity::from_raw_u32(1).unwrap()],
            "an agent clamped into an edge cell must still be found by a nearby in-bounds probe"
        );
    }

    /// Every property-test trial samples `bounds >= 120` with `radius < 90`,
    /// so `cols = ceil(bounds.x / cell_size) >= 2` always; the fixed-`BOUNDS`
    /// unit tests bottom out at 4 columns. Neither reaches the `cols == rows
    /// == 1` window collapse in `cell_of`/`for_each_candidate`, where
    /// `saturating_sub(1)` and `.min(cols - 1)` fold every neighbour scan
    /// down to a single cell.
    #[test]
    fn single_cell_grid_collapses_without_panicking() {
        let bounds = Vec2::new(30.0, 30.0);
        let mut grid = SpatialGrid::new(bounds, 50.0);
        assert_eq!(grid.dims(), (1, 1));

        let near = agent(1, Vec2::new(1.0, 1.0));
        let far = agent(2, Vec2::new(14.0, 14.0));
        grid.insert(near);
        grid.insert(far);
        assert_eq!(grid.len(), 2);

        // Must not panic despite every col/row window collapsing to index 0.
        let mut candidates = Vec::new();
        grid.for_each_candidate(Vec2::new(1.0, 1.0), |a| candidates.push(a.entity));
        candidates.sort();
        let mut all = vec![near.entity, far.entity];
        all.sort();
        assert_eq!(
            candidates, all,
            "single-cell grid must still yield every agent as a candidate"
        );

        // The grid over-reports candidates by design; the caller's distance
        // filter must still separate the genuinely-in-radius agent from the
        // merely-in-the-same-bucket one.
        assert_eq!(
            grid_neighbors(&grid, Vec2::new(1.0, 1.0), 5.0),
            vec![Entity::from_raw_u32(1).unwrap()]
        );
    }

    #[test]
    fn corners_and_edges_do_not_panic() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        let half = BOUNDS / 2.0;
        for corner in [
            half,
            -half,
            Vec2::new(half.x, -half.y),
            Vec2::new(-half.x, half.y),
        ] {
            grid.insert(agent(1, corner));
            grid.for_each_candidate(corner, |_| {});
        }
    }

    /// The load-bearing test. The 3x3 candidate scan is only correct because
    /// `cell_size >= perception_radius`; this asserts the consequence directly
    /// against a naive O(n^2) oracle rather than trusting the invariant.
    #[test]
    fn grid_neighbors_match_naive_neighbors_for_random_populations() {
        let mut rng = ChaCha8Rng::seed_from_u64(0xB01D);
        for trial in 0..200 {
            let radius = rng.random_range(5.0_f32..90.0);
            let bounds = Vec2::new(
                rng.random_range(120.0_f32..900.0),
                rng.random_range(120.0_f32..900.0),
            );
            let half = bounds / 2.0;

            let count = rng.random_range(1_usize..120);
            let agents: Vec<Agent> = (0..count)
                .map(|i| {
                    agent(
                        i as u32,
                        Vec2::new(
                            rng.random_range(-half.x..half.x),
                            rng.random_range(-half.y..half.y),
                        ),
                    )
                })
                .collect();

            let mut grid = SpatialGrid::new(bounds, radius);
            for a in &agents {
                grid.insert(*a);
            }

            for _ in 0..10 {
                let probe = Vec2::new(
                    rng.random_range(-half.x..half.x),
                    rng.random_range(-half.y..half.y),
                );
                assert_eq!(
                    grid_neighbors(&grid, probe, radius),
                    naive_neighbors(&agents, probe, radius),
                    "trial {trial}: grid disagreed with naive scan at {probe:?} \
                     (radius {radius}, bounds {bounds:?})"
                );
            }
        }
    }
}
