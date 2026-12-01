use std::collections::HashMap;
use std::f32::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::model::{CircleRing, GraphEdge, GraphError, GraphNode, LayoutMode};
use crate::viewport::Viewport;

/// Tunable physics and orbit layout parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutConfig {
    /// Pairwise repulsion constant.
    pub repulsion: f32,
    /// Distance beyond which pairwise repulsion is skipped for speed.
    pub repulsion_cutoff: f32,
    /// Softening term added to squared distance to prevent singularities.
    pub softening: f32,
    /// Spring attraction stiffness along edges.
    pub spring_stiffness: f32,
    /// Base spring rest length before closeness weighting.
    pub base_spring_length: f32,
    /// Gentle radial attraction toward each node's `CircleRing` orbit radius.
    pub ring_gravity: f32,
    /// Per-frame velocity damping at 60 fps (`0 < damping < 1`).
    pub damping: f32,
    /// Maximum node speed in world units per second.
    pub max_speed: f32,
    /// Half-extent of the simulation bounds (`[-bounds, bounds]`).
    pub bounds: f32,
    /// Radial spacing between concentric orbit rings.
    pub ring_spacing: f32,
    /// Kinetic energy threshold below which `settle` stops early.
    pub settle_threshold: f32,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            repulsion: 65_000.0,
            repulsion_cutoff: 320.0,
            softening: 100.0,
            spring_stiffness: 1.8,
            base_spring_length: 220.0,
            ring_gravity: 1.2,
            damping: 0.85,
            max_speed: 600.0,
            bounds: 1_200.0,
            ring_spacing: 130.0,
            settle_threshold: 0.5,
        }
    }
}

/// Summary returned by [`RelationshipGraph::settle`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettleResult {
    pub steps: usize,
    pub converged: bool,
    pub final_energy: f32,
}

/// Relationship web graph with force-directed physics, orbit layout, and drag/hit-test helpers.
#[derive(Debug, Clone)]
pub struct RelationshipGraph {
    nodes: Vec<GraphNode>,
    edges: Vec<GraphEdge>,
    index_by_id: HashMap<String, usize>,
    resolved_edges: Vec<(usize, usize, f32)>,
    mode: LayoutMode,
    config: LayoutConfig,
    // Pre-allocated scratch force accumulators so `step` performs zero heap allocations.
    fx: Vec<f32>,
    fy: Vec<f32>,
}

impl RelationshipGraph {
    /// Create a new graph with "You" anchored at `(0, 0)`.
    pub fn new(self_id: impl Into<String>, self_label: impl Into<String>) -> Self {
        let mut graph = Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            index_by_id: HashMap::new(),
            resolved_edges: Vec::new(),
            mode: LayoutMode::ForceDirected,
            config: LayoutConfig::default(),
            fx: Vec::new(),
            fy: Vec::new(),
        };
        graph.add_node(GraphNode::new_self(self_id, self_label));
        graph
    }

    pub fn with_config(mut self, config: LayoutConfig) -> Self {
        self.config = config;
        self
    }

    pub fn config(&self) -> &LayoutConfig {
        &self.config
    }

    pub fn layout_mode(&self) -> LayoutMode {
        self.mode
    }

    /// Switch layout mode. Switching to [`LayoutMode::Orbit`] immediately arranges rings.
    pub fn set_layout_mode(&mut self, mode: LayoutMode) {
        self.mode = mode;
        if mode == LayoutMode::Orbit {
            self.apply_orbit_layout();
        }
    }

    pub fn nodes(&self) -> &[GraphNode] {
        &self.nodes
    }

    pub fn edges(&self) -> &[GraphEdge] {
        &self.edges
    }

    pub fn node(&self, id: &str) -> Option<&GraphNode> {
        self.index_by_id.get(id).map(|&idx| &self.nodes[idx])
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut GraphNode> {
        self.index_by_id
            .get(id)
            .copied()
            .map(|idx| &mut self.nodes[idx])
    }

    /// Insert or replace a node. Self nodes are always pinned at `(0, 0)`.
    pub fn add_node(&mut self, mut node: GraphNode) {
        if node.is_self || node.circle == CircleRing::SelfCenter {
            node.is_self = true;
            node.circle = CircleRing::SelfCenter;
            node.pinned = true;
            node.x = 0.0;
            node.y = 0.0;
            node.vx = 0.0;
            node.vy = 0.0;
        }
        if let Some(&idx) = self.index_by_id.get(&node.id) {
            self.nodes[idx] = node;
            return;
        }
        let idx = self.nodes.len();
        self.index_by_id.insert(node.id.clone(), idx);
        self.nodes.push(node);
        self.fx.push(0.0);
        self.fy.push(0.0);
        self.rebuild_resolved_edges();
    }

    /// Add an edge between two nodes. Unresolved endpoints are retained and resolved once added.
    pub fn add_edge(&mut self, edge: GraphEdge) {
        if let (Some(&a), Some(&b)) = (
            self.index_by_id.get(&edge.source),
            self.index_by_id.get(&edge.target),
        ) {
            if a != b {
                self.resolved_edges.push((a, b, edge.weight));
            }
        }
        self.edges.push(edge);
    }

    fn rebuild_resolved_edges(&mut self) {
        self.resolved_edges.clear();
        for edge in &self.edges {
            if let (Some(&a), Some(&b)) = (
                self.index_by_id.get(&edge.source),
                self.index_by_id.get(&edge.target),
            ) {
                if a != b {
                    self.resolved_edges.push((a, b, edge.weight));
                }
            }
        }
    }

    /// Advance the force-directed physics simulation by `dt` seconds.
    /// Returns total kinetic energy (`sum(vx^2 + vy^2)`).
    pub fn step(&mut self, dt: f32) -> f32 {
        let n = self.nodes.len();
        if n <= 1 || self.mode == LayoutMode::Orbit {
            return 0.0;
        }
        let dt = dt.clamp(1e-4, 0.05);
        let cfg = &self.config;
        let cutoff_sq = cfg.repulsion_cutoff * cfg.repulsion_cutoff;
        let softening = cfg.softening.max(1.0);
        let repulsion = cfg.repulsion;

        self.fx.fill(0.0);
        self.fy.fill(0.0);

        // 1. Pairwise repulsion with spatial cutoff (zero allocations, tight index loop).
        let nodes = &self.nodes;
        let fx = &mut self.fx;
        let fy = &mut self.fy;

        for i in 0..n {
            let xi = nodes[i].x;
            let yi = nodes[i].y;
            let mut fxi = fx[i];
            let mut fyi = fy[i];

            for j in (i + 1)..n {
                let mut dx = xi - nodes[j].x;
                let mut dy = yi - nodes[j].y;
                let dist_sq = dx * dx + dy * dy;
                if dist_sq > cutoff_sq {
                    continue;
                }
                // Deterministic tie-breaker if two nodes sit on the exact same point.
                if dist_sq < 1e-4 {
                    let angle = ((i * 31 + j * 17) as f32) * 0.75;
                    dx = angle.cos() * 0.5;
                    dy = angle.sin() * 0.5;
                }
                let inv_denom = 1.0 / (dist_sq + softening);
                let dist = (dist_sq + 1e-4).sqrt();
                let force = repulsion * inv_denom / dist;
                let dfx = dx * force;
                let dfy = dy * force;

                fxi += dfx;
                fyi += dfy;
                fx[j] -= dfx;
                fy[j] -= dfy;
            }
            fx[i] = fxi;
            fy[i] = fyi;
        }

        // 2. Spring attraction along edges weighted by closeness.
        let k_spring = cfg.spring_stiffness;
        let base_len = cfg.base_spring_length;
        for &(a, b, weight) in &self.resolved_edges {
            let dx = nodes[b].x - nodes[a].x;
            let dy = nodes[b].y - nodes[a].y;
            let dist = (dx * dx + dy * dy).sqrt().max(1e-3);
            let rest = base_len * (1.35 - 0.85 * weight);
            let stretch = dist - rest;
            let force = k_spring * stretch * (0.4 + 0.6 * weight);
            let dfx = (dx / dist) * force;
            let dfy = (dy / dist) * force;
            fx[a] += dfx;
            fy[a] += dfy;
            fx[b] -= dfx;
            fy[b] -= dfy;
        }

        // 3. Gentle radial attraction toward each node's closeness ring.
        let ring_g = cfg.ring_gravity;
        let ring_spacing = cfg.ring_spacing;
        for i in 0..n {
            if nodes[i].is_self || nodes[i].pinned {
                continue;
            }
            let target_r = nodes[i].circle.orbit_radius(ring_spacing);
            let r = nodes[i].x.hypot(nodes[i].y);
            if r > 1e-3 {
                let radial_delta = target_r - r;
                let scale = ring_g * radial_delta / r;
                fx[i] += nodes[i].x * scale;
                fy[i] += nodes[i].y * scale;
            } else {
                let angle = (i as f32) * 2.399_963; // golden angle
                fx[i] += angle.cos() * target_r * ring_g;
                fy[i] += angle.sin() * target_r * ring_g;
            }
        }

        // 4. Semi-implicit Euler integration with damping, speed clamp, and bounds clamp.
        let damp = cfg.damping.clamp(0.1, 0.99).powf(dt * 60.0);
        let max_speed_sq = cfg.max_speed * cfg.max_speed;
        let bounds = cfg.bounds;
        let mut energy = 0.0_f32;

        for i in 0..n {
            let node = &mut self.nodes[i];
            if node.is_self {
                node.x = 0.0;
                node.y = 0.0;
                node.vx = 0.0;
                node.vy = 0.0;
                continue;
            }
            if node.pinned {
                node.vx = 0.0;
                node.vy = 0.0;
                continue;
            }

            let mut vx = (node.vx + self.fx[i] * dt) * damp;
            let mut vy = (node.vy + self.fy[i] * dt) * damp;
            let speed_sq = vx * vx + vy * vy;
            if speed_sq > max_speed_sq {
                let scale = cfg.max_speed / speed_sq.sqrt();
                vx *= scale;
                vy *= scale;
            }

            let nx = (node.x + vx * dt).clamp(-bounds, bounds);
            let ny = (node.y + vy * dt).clamp(-bounds, bounds);
            if nx.abs() >= bounds {
                vx *= -0.2;
            }
            if ny.abs() >= bounds {
                vy *= -0.2;
            }

            node.vx = vx;
            node.vy = vy;
            node.x = nx;
            node.y = ny;
            energy += vx * vx + vy * vy;
        }

        energy
    }

    /// Run physics steps until the graph settles below `settle_threshold` or reaches `max_steps`.
    pub fn settle(&mut self, max_steps: usize) -> SettleResult {
        if self.mode == LayoutMode::Orbit {
            self.apply_orbit_layout();
            return SettleResult {
                steps: 0,
                converged: true,
                final_energy: 0.0,
            };
        }
        let dt = 1.0 / 60.0;
        let threshold = self.config.settle_threshold;
        let mut final_energy = 0.0;
        for step_idx in 1..=max_steps {
            final_energy = self.step(dt);
            if final_energy < threshold {
                return SettleResult {
                    steps: step_idx,
                    converged: true,
                    final_energy,
                };
            }
        }
        SettleResult {
            steps: max_steps,
            converged: final_energy < threshold,
            final_energy,
        }
    }

    /// Place circles (`Inner`, `Close`, `Friends`, `Acquaintances`) on concentric rings
    /// around "You" `(0, 0)` with even angular distribution per ring.
    pub fn apply_orbit_layout(&mut self) {
        let spacing = self.config.ring_spacing;
        let rings = [
            CircleRing::Inner,
            CircleRing::Close,
            CircleRing::Friends,
            CircleRing::Acquaintances,
        ];

        for node in &mut self.nodes {
            if node.is_self || node.circle == CircleRing::SelfCenter {
                node.x = 0.0;
                node.y = 0.0;
                node.vx = 0.0;
                node.vy = 0.0;
            }
        }

        for (ring_idx, &ring) in rings.iter().enumerate() {
            let member_indices: Vec<usize> = self
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| !n.is_self && n.circle == ring)
                .map(|(i, _)| i)
                .collect();
            let count = member_indices.len();
            if count == 0 {
                continue;
            }
            let radius = ring.orbit_radius(spacing);
            // Slight per-ring phase offset so rings don't stack directly in straight spokes.
            let phase_offset = (ring_idx as f32) * 0.35;
            for (k, idx) in member_indices.into_iter().enumerate() {
                let angle = phase_offset + (k as f32) * (TAU / count as f32);
                let node = &mut self.nodes[idx];
                node.x = radius * angle.cos();
                node.y = radius * angle.sin();
                node.vx = 0.0;
                node.vy = 0.0;
            }
        }
    }

    /// Hit-test a tap/click in screen coordinates and return the id of the topmost node under it.
    pub fn hit_test(&self, screen_x: f32, screen_y: f32, viewport: &Viewport) -> Option<&str> {
        let (wx, wy) = viewport.screen_to_world(screen_x, screen_y);
        // Iterate in reverse so later-drawn nodes win ties, and prefer closer centre if overlapping.
        let mut best: Option<(&str, f32)> = None;
        for node in self.nodes.iter().rev() {
            let dx = wx - node.x;
            let dy = wy - node.y;
            let dist_sq = dx * dx + dy * dy;
            let hit_r = node.radius;
            if dist_sq <= hit_r * hit_r {
                match best {
                    None => best = Some((node.id.as_str(), dist_sq)),
                    Some((_, best_sq)) if dist_sq < best_sq => {
                        best = Some((node.id.as_str(), dist_sq));
                    }
                    _ => {}
                }
            }
        }
        best.map(|(id, _)| id)
    }

    /// Begin dragging a node (pins it so physics doesn't fight the pointer).
    pub fn begin_drag(&mut self, node_id: &str) -> Result<(), GraphError> {
        let node = self
            .node_mut(node_id)
            .ok_or_else(|| GraphError::NodeNotFound(node_id.to_string()))?;
        node.pinned = true;
        node.vx = 0.0;
        node.vy = 0.0;
        Ok(())
    }

    /// Move a dragged node to the given screen coordinates.
    /// The central "You" node always remains anchored at `(0, 0)`.
    pub fn drag_to_screen(
        &mut self,
        node_id: &str,
        screen_x: f32,
        screen_y: f32,
        viewport: &Viewport,
    ) -> Result<(), GraphError> {
        let (wx, wy) = viewport.screen_to_world(screen_x, screen_y);
        let bounds = self.config.bounds;
        let node = self
            .node_mut(node_id)
            .ok_or_else(|| GraphError::NodeNotFound(node_id.to_string()))?;
        if node.is_self {
            node.x = 0.0;
            node.y = 0.0;
            node.vx = 0.0;
            node.vy = 0.0;
            return Ok(());
        }
        node.x = wx.clamp(-bounds, bounds);
        node.y = wy.clamp(-bounds, bounds);
        node.vx = 0.0;
        node.vy = 0.0;
        Ok(())
    }

    /// Finish dragging a node, optionally keeping it pinned in its new position.
    pub fn end_drag(&mut self, node_id: &str, keep_pinned: bool) -> Result<(), GraphError> {
        let node = self
            .node_mut(node_id)
            .ok_or_else(|| GraphError::NodeNotFound(node_id.to_string()))?;
        node.pinned = if node.is_self { true } else { keep_pinned };
        Ok(())
    }
}
