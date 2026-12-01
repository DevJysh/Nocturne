use serde::{Deserialize, Serialize};

/// 2D camera viewport supporting pan, pinch-zoom around a focal point, and coordinate transforms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub min_zoom: f32,
    pub max_zoom: f32,
}

impl Viewport {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width: width.max(1.0),
            height: height.max(1.0),
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
            min_zoom: 0.2,
            max_zoom: 4.0,
        }
    }

    /// Resize the viewport while preserving pan and zoom.
    pub fn resize(&mut self, width: f32, height: f32) {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
    }

    /// Convert world coordinates (where `(0, 0)` is "You") into screen pixel coordinates.
    pub fn world_to_screen(&self, wx: f32, wy: f32) -> (f32, f32) {
        let sx = wx * self.zoom + self.width * 0.5 + self.pan_x;
        let sy = wy * self.zoom + self.height * 0.5 + self.pan_y;
        (sx, sy)
    }

    /// Convert screen pixel coordinates into world coordinates.
    pub fn screen_to_world(&self, sx: f32, sy: f32) -> (f32, f32) {
        let wx = (sx - self.width * 0.5 - self.pan_x) / self.zoom;
        let wy = (sy - self.height * 0.5 - self.pan_y) / self.zoom;
        (wx, wy)
    }

    /// Pan the viewport by a delta in screen pixels.
    pub fn pan(&mut self, dx_screen: f32, dy_screen: f32) {
        if dx_screen.is_finite() {
            self.pan_x += dx_screen;
        }
        if dy_screen.is_finite() {
            self.pan_y += dy_screen;
        }
    }

    /// Apply a pinch-zoom gesture centred at `(focal_sx, focal_sy)` in screen coordinates.
    /// Keeps the world point under the focal point stationary on screen.
    pub fn pinch_zoom(&mut self, scale_factor: f32, focal_sx: f32, focal_sy: f32) {
        if !scale_factor.is_finite() || scale_factor <= 0.0 {
            return;
        }
        let (wx, wy) = self.screen_to_world(focal_sx, focal_sy);
        self.zoom = (self.zoom * scale_factor).clamp(self.min_zoom, self.max_zoom);
        // Solve for pan so world_to_screen(wx, wy) == (focal_sx, focal_sy)
        self.pan_x = focal_sx - self.width * 0.5 - wx * self.zoom;
        self.pan_y = focal_sy - self.height * 0.5 - wy * self.zoom;
    }

    /// Reset camera back to "You" at screen centre with zoom 1.0.
    pub fn reset(&mut self) {
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.zoom = 1.0;
    }
}
