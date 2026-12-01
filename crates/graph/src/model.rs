use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by graph operations.
#[derive(Debug, Error, PartialEq)]
pub enum GraphError {
    #[error("node not found: {0}")]
    NodeNotFound(String),
}

/// Closeness circles radiating outward from "You" at the centre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CircleRing {
    SelfCenter = 0,
    Inner = 1,
    Close = 2,
    Friends = 3,
    Acquaintances = 4,
}

impl CircleRing {
    /// Target orbit radius in world units for each ring.
    pub fn orbit_radius(self, ring_spacing: f32) -> f32 {
        match self {
            CircleRing::SelfCenter => 0.0,
            CircleRing::Inner => ring_spacing,
            CircleRing::Close => ring_spacing * 2.0,
            CircleRing::Friends => ring_spacing * 3.0,
            CircleRing::Acquaintances => ring_spacing * 4.0,
        }
    }
}

/// Relationship category between two nodes, with Peacock-palette defaults.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RelationshipKind {
    Partner,
    Family,
    BestFriend,
    Friend,
    Colleague,
    Mentor,
    Acquaintance,
    Custom(String),
}

impl RelationshipKind {
    /// Default Peacock palette hex colour for this relationship kind.
    pub fn default_color(&self) -> &'static str {
        match self {
            RelationshipKind::Partner => "#E0A23B",      // gold
            RelationshipKind::Family => "#F2A65A",       // copper
            RelationshipKind::BestFriend => "#19B5C9",   // peacock teal
            RelationshipKind::Friend => "#6C5CE7",       // royal violet
            RelationshipKind::Colleague => "#7A2A6B",    // plum
            RelationshipKind::Mentor => "#FDECD7",       // cream
            RelationshipKind::Acquaintance => "#4B2E9E", // deep violet
            RelationshipKind::Custom(_) => "#19B5C9",    // peacock teal
        }
    }
}

/// Active layout algorithm for the relationship web graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutMode {
    ForceDirected,
    Orbit,
}

/// A person (or "You") rendered as a feather-eye node in the web graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    pub avatar_ref: Option<String>,
    pub circle: CircleRing,
    pub arcana_badge: Option<String>,
    pub pinned: bool,
    pub is_self: bool,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
}

impl GraphNode {
    /// Create a person node with sensible defaults.
    pub fn new(id: impl Into<String>, label: impl Into<String>, circle: CircleRing) -> Self {
        let is_self = circle == CircleRing::SelfCenter;
        Self {
            id: id.into(),
            label: label.into(),
            avatar_ref: None,
            circle,
            arcana_badge: None,
            pinned: is_self,
            is_self,
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            radius: if is_self { 36.0 } else { 28.0 },
        }
    }

    /// Create the central "You" node anchored at `(0, 0)`.
    pub fn new_self(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(id, label, CircleRing::SelfCenter)
    }

    pub fn with_position(mut self, x: f32, y: f32) -> Self {
        if !self.is_self {
            self.x = x;
            self.y = y;
        }
        self
    }

    pub fn with_avatar(mut self, avatar_ref: impl Into<String>) -> Self {
        self.avatar_ref = Some(avatar_ref.into());
        self
    }

    pub fn with_arcana_badge(mut self, badge: impl Into<String>) -> Self {
        self.arcana_badge = Some(badge.into());
        self
    }

    pub fn with_radius(mut self, radius: f32) -> Self {
        self.radius = radius.max(4.0);
        self
    }
}

/// A relationship edge between two nodes, weighted and coloured by closeness.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
    pub kind: RelationshipKind,
    pub weight: f32,
    pub color: String,
}

impl GraphEdge {
    pub fn new(
        source: impl Into<String>,
        target: impl Into<String>,
        kind: RelationshipKind,
        weight: f32,
    ) -> Self {
        let color = kind.default_color().to_string();
        Self {
            source: source.into(),
            target: target.into(),
            kind,
            weight: weight.clamp(0.05, 1.0),
            color,
        }
    }

    pub fn with_color(mut self, color: impl Into<String>) -> Self {
        self.color = color.into();
        self
    }
}
