//! The camera of the viewport. The world is right-handed with Z up, in
//! millimetres. The camera orbits a target point; its state is kept in
//! `f64` so models far from the origin stay steady, and matrices handed to
//! the GPU are made relative to the eye.

use glam::dcamera::rh::{proj::directx, view};
use glam::{DMat4, DVec2, DVec3, Mat4};

/// How the scene is projected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projection {
    /// Vertical field of view in radians.
    Perspective {
        fov_y: f64,
    },
    Orthographic,
}

/// Standard views, as in the orientation cube.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardView {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    Isometric,
}

impl StandardView {
    pub const ALL: [StandardView; 7] = [
        StandardView::Front,
        StandardView::Back,
        StandardView::Left,
        StandardView::Right,
        StandardView::Top,
        StandardView::Bottom,
        StandardView::Isometric,
    ];

    /// Yaw and pitch of the view. Front looks along +Y (from −Y), Right
    /// looks along −X, Top looks down −Z.
    pub fn angles(self) -> (f64, f64) {
        use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
        match self {
            StandardView::Front => (-FRAC_PI_2, 0.0),
            StandardView::Back => (FRAC_PI_2, 0.0),
            StandardView::Right => (0.0, 0.0),
            StandardView::Left => (PI, 0.0),
            StandardView::Top => (-FRAC_PI_2, FRAC_PI_2),
            StandardView::Bottom => (-FRAC_PI_2, -FRAC_PI_2),
            // The classic isometric view from front-right-top.
            StandardView::Isometric => (-FRAC_PI_4, (1.0f64 / 2f64.sqrt()).atan()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The point the camera orbits around.
    pub target: DVec3,
    /// Distance from the target to the eye, in millimetres.
    pub distance: f64,
    /// Angle around Z, from +X, of the direction from the target to the eye.
    pub yaw: f64,
    /// Angle above the XY plane of the direction from the target to the eye.
    pub pitch: f64,
    pub projection: Projection,
}

/// Pitch stays a hair off the poles so "up" is always defined.
const PITCH_LIMIT: f64 = std::f64::consts::FRAC_PI_2 - 1e-6;
/// The room left round what is fitted into the view.
const FRAME_ROOM: f64 = 1.15;
pub const MIN_DISTANCE: f64 = 1e-3;
pub const MAX_DISTANCE: f64 = 1e7;

impl Default for Camera {
    fn default() -> Self {
        let (yaw, pitch) = StandardView::Isometric.angles();
        Self {
            target: DVec3::ZERO,
            distance: 300.0,
            yaw,
            pitch,
            projection: Projection::Perspective {
                fov_y: 40f64.to_radians(),
            },
        }
    }
}

impl Camera {
    /// Unit vector from the target towards the eye.
    pub fn back(&self) -> DVec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        DVec3::new(cp * cy, cp * sy, sp)
    }

    pub fn eye(&self) -> DVec3 {
        self.target + self.back() * self.distance
    }

    /// Screen right and up as world vectors.
    pub fn right_up(&self) -> (DVec3, DVec3) {
        let forward = -self.back();
        let right = forward.cross(DVec3::Z).try_normalize().unwrap_or_else(|| {
            // Looking straight down or up: right follows the yaw.
            DVec3::new(-self.yaw.sin(), self.yaw.cos(), 0.0)
        });
        let up = right.cross(forward);
        (right, up)
    }

    /// Looks against `normal`: the camera sits on its side.
    pub fn look_along(&mut self, normal: DVec3) {
        let Some(n) = normal.try_normalize() else {
            return;
        };
        // Straight down or up there is no way round to take from the
        // normal: the one of the top view keeps x to the right.
        self.yaw = if n.x.hypot(n.y) < 1e-6 {
            StandardView::Top.angles().0
        } else {
            n.y.atan2(n.x)
        }
        .rem_euclid(std::f64::consts::TAU);
        self.pitch = n.z.clamp(-1.0, 1.0).asin().clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    pub fn set_view(&mut self, view: StandardView) {
        let (yaw, pitch) = view.angles();
        self.yaw = yaw;
        self.pitch = pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Turns the camera around the target by a drag of `delta` points.
    pub fn orbit(&mut self, delta: DVec2) {
        const SPEED: f64 = 0.008;
        self.yaw -= delta.x * SPEED;
        self.pitch = (self.pitch + delta.y * SPEED).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        self.yaw = self.yaw.rem_euclid(std::f64::consts::TAU);
    }

    /// Turns as [`Camera::orbit`] does, but round `pivot`: what is under
    /// the pointer stays where it is on screen.
    pub fn orbit_about(&mut self, pivot: DVec3, delta: DVec2) {
        let (right, up) = self.right_up();
        let back = self.back();
        let off = self.target - pivot;
        let parts = [off.dot(right), off.dot(up), off.dot(back)];
        self.orbit(delta);
        let (right, up) = self.right_up();
        self.target = pivot + right * parts[0] + up * parts[1] + self.back() * parts[2];
    }

    /// The camera a fraction `t` of the way from `self` to `to`, turning
    /// the short way round.
    pub fn toward(&self, to: &Camera, t: f64) -> Camera {
        use std::f64::consts::{PI, TAU};
        let t = t.clamp(0.0, 1.0);
        let turn = (to.yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        Camera {
            target: self.target.lerp(to.target, t),
            distance: self.distance + (to.distance - self.distance) * t,
            yaw: self.yaw + turn * t,
            pitch: self.pitch + (to.pitch - self.pitch) * t,
            projection: to.projection,
        }
    }

    /// World size of one point at the target, for a viewport `height`
    /// points tall.
    pub fn units_per_point(&self, height: f64) -> f64 {
        self.view_height() / height.max(1.0)
    }

    /// Height of the visible area at the target, in millimetres.
    pub fn view_height(&self) -> f64 {
        match self.projection {
            Projection::Perspective { fov_y } => 2.0 * self.distance * (fov_y / 2.0).tan(),
            // The orthographic view shows what the perspective one would
            // show at the target, so switching keeps the size.
            Projection::Orthographic => 2.0 * self.distance * (20f64.to_radians()).tan(),
        }
    }

    /// Moves the view so the scene follows a drag of `delta` points.
    pub fn pan(&mut self, delta: DVec2, viewport_height: f64) {
        let scale = self.units_per_point(viewport_height);
        let (right, up) = self.right_up();
        self.target += (-right * delta.x + up * delta.y) * scale;
    }

    /// Zooms by `factor` (> 1 comes closer) keeping the point under the
    /// cursor in place. `cursor` is relative to the viewport centre, in
    /// points, y down.
    pub fn zoom(&mut self, factor: f64, cursor: DVec2, viewport_height: f64) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let before = self.units_per_point(viewport_height);
        let distance = (self.distance / factor).clamp(MIN_DISTANCE, MAX_DISTANCE);
        let after = before * distance / self.distance;
        self.distance = distance;
        // The world point under the cursor on the target plane moved by
        // cursor × (before − after); move the target the same way.
        let (right, up) = self.right_up();
        self.target += (right * cursor.x - up * cursor.y) * (before - after);
    }

    /// Fits a sphere of `radius` around `center` into the view.
    pub fn frame(&mut self, center: DVec3, radius: f64) {
        self.target = center;
        let radius = radius.max(MIN_DISTANCE);
        self.distance = match self.projection {
            Projection::Perspective { fov_y } => radius / (fov_y / 2.0).sin(),
            Projection::Orthographic => radius / (20f64.to_radians()).tan(),
        }
        .clamp(MIN_DISTANCE, MAX_DISTANCE);
    }

    /// Fits the box from `lo` to `hi` into a view `aspect` times wider than
    /// high as it is seen from here, with a little room round it.
    pub fn frame_box(&mut self, lo: DVec3, hi: DVec3, aspect: f64) {
        let half = ((hi - lo) / 2.0).max(DVec3::splat(0.5));
        let (right, up) = self.right_up();
        let back = self.back();
        let (tan, deep) = match self.projection {
            Projection::Perspective { fov_y } => ((fov_y / 2.0).tan(), 1.0),
            Projection::Orthographic => (20f64.to_radians().tan(), 0.0),
        };
        let aspect = aspect.max(0.1);
        let mut distance = 0.0f64;
        for k in 0..8 {
            let side = |bit: i32| if k & bit == 0 { -1.0 } else { 1.0 };
            let p = half * DVec3::new(side(1), side(2), side(4));
            let seen = p.dot(up).abs().max(p.dot(right).abs() / aspect);
            distance = distance.max(seen * FRAME_ROOM / tan + deep * p.dot(back));
        }
        self.target = (lo + hi) / 2.0;
        self.distance = distance.clamp(MIN_DISTANCE, MAX_DISTANCE);
    }

    pub fn toggle_projection(&mut self) {
        self.projection = match self.projection {
            Projection::Perspective { .. } => Projection::Orthographic,
            Projection::Orthographic => Projection::Perspective {
                fov_y: 40f64.to_radians(),
            },
        };
    }

    /// Near and far planes: wide enough for the grid to reach the horizon,
    /// tight enough for depth precision around the target.
    fn clip(&self) -> (f64, f64) {
        let near = (self.distance * 0.01).max(MIN_DISTANCE * 0.1);
        (near, self.distance * 1000.0 + 1.0)
    }

    /// View matrix with the eye at the origin.
    pub fn view_rotation(&self) -> DMat4 {
        let (_, up) = self.right_up();
        view::look_to_mat4(DVec3::ZERO, -self.back(), up)
    }

    /// Projection matrix for a viewport of `aspect` = width / height, with
    /// depth from 0 (near) to 1 (far) as wgpu expects.
    pub fn projection_matrix(&self, aspect: f64) -> DMat4 {
        let (near, far) = self.clip();
        match self.projection {
            Projection::Perspective { fov_y } => {
                directx::perspective(fov_y, aspect.max(1e-6), near, far)
            }
            Projection::Orthographic => {
                let h = self.view_height() / 2.0;
                let w = h * aspect;
                // The ortho eye sits far back so nothing in front of the
                // target is cut off.
                directx::orthographic(-w, w, -h, h, -far, far)
            }
        }
    }

    /// The matrix the GPU gets: world positions relative to the eye go in,
    /// clip coordinates come out. Subtracting the eye on the CPU in `f64`
    /// keeps precision far from the origin.
    pub fn eye_relative_view_projection(&self, aspect: f64) -> Mat4 {
        (self.projection_matrix(aspect) * self.view_rotation()).as_mat4()
    }

    /// The full world-to-clip matrix, in `f64`.
    pub fn view_projection(&self, aspect: f64) -> DMat4 {
        self.projection_matrix(aspect) * self.view_rotation() * DMat4::from_translation(-self.eye())
    }

    /// Where `point` lands in the viewport, relative to its centre in
    /// points (y down), or `None` behind the eye.
    pub fn project(&self, point: DVec3, width: f64, height: f64) -> Option<DVec2> {
        self.projector(width, height)(point)
    }

    /// [`Self::project`] for many points: the camera's matrix is made once.
    pub fn projector(&self, width: f64, height: f64) -> impl Fn(DVec3) -> Option<DVec2> + use<> {
        let matrix = self.view_projection(width / height.max(1.0));
        move |point: DVec3| {
            let clip = matrix * point.extend(1.0);
            if clip.w <= 0.0 {
                return None;
            }
            let ndc = clip.truncate() / clip.w;
            Some(DVec2::new(ndc.x * width / 2.0, -ndc.y * height / 2.0))
        }
    }

    /// The ray under a viewport position (centre-relative points, y down):
    /// origin and unit direction.
    pub fn ray(&self, at: DVec2, width: f64, height: f64) -> (DVec3, DVec3) {
        let inverse = self.view_projection(width / height.max(1.0)).inverse();
        let ndc = DVec2::new(at.x * 2.0 / width, -at.y * 2.0 / height);
        let near = inverse.project_point3(ndc.extend(0.0));
        let far = inverse.project_point3(ndc.extend(1.0));
        (near, (far - near).normalize_or_zero())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const W: f64 = 800.0;
    const H: f64 = 600.0;

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-6 * (1.0 + a.length().max(b.length()))
    }

    #[test]
    fn the_target_is_in_the_centre_in_both_projections() {
        let mut camera = Camera {
            target: DVec3::new(1e6, -2e6, 50.0),
            ..Camera::default()
        };
        for _ in 0..2 {
            let p = camera.project(camera.target, W, H).unwrap();
            assert!(p.length() < 1e-6, "{p:?}");
            camera.toggle_projection();
        }
    }

    #[test]
    fn z_is_up_on_screen_in_the_front_view() {
        let mut camera = Camera::default();
        camera.set_view(StandardView::Front);
        let up = camera.project(DVec3::new(0.0, 0.0, 10.0), W, H).unwrap();
        let right = camera.project(DVec3::new(10.0, 0.0, 0.0), W, H).unwrap();
        assert!(up.y < 0.0 && up.x.abs() < 1e-9, "{up:?}");
        assert!(right.x > 0.0 && right.y.abs() < 1e-9, "{right:?}");
        assert!(close(camera.back(), DVec3::new(0.0, -1.0, 0.0)));
    }

    #[test]
    fn top_view_has_x_right_and_y_up() {
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        let x = camera.project(DVec3::new(10.0, 0.0, 0.0), W, H).unwrap();
        let y = camera.project(DVec3::new(0.0, 10.0, 0.0), W, H).unwrap();
        assert!(x.x > 0.0 && x.y.abs() < 1e-6, "{x:?}");
        assert!(y.y < 0.0 && y.x.abs() < 1e-6, "{y:?}");
    }

    #[test]
    fn orbit_keeps_distance_and_clamps_pitch() {
        let mut camera = Camera::default();
        let d = (camera.eye() - camera.target).length();
        camera.orbit(DVec2::new(120.0, 10_000.0));
        assert!(((camera.eye() - camera.target).length() - d).abs() < 1e-9);
        assert!(camera.pitch < std::f64::consts::FRAC_PI_2);
        let (right, up) = camera.right_up();
        assert!(right.is_finite() && up.is_finite());
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        for projection in [Projection::Orthographic, Camera::default().projection] {
            let mut camera = Camera {
                projection,
                ..Camera::default()
            };
            camera.set_view(StandardView::Top);
            let cursor = DVec2::new(150.0, -80.0);
            let hit = |c: &Camera| {
                let (o, d) = c.ray(cursor, W, H);
                o + d * (-o.z / d.z)
            };
            let before = hit(&camera);
            camera.zoom(1.5, cursor, H);
            let after = hit(&camera);
            assert!(
                (before - after).length() < 1e-6 * camera.distance,
                "{before:?} {after:?}"
            );
        }
    }

    #[test]
    fn pan_moves_the_scene_with_the_cursor() {
        let mut camera = Camera::default();
        camera.set_view(StandardView::Front);
        let p = DVec3::new(0.0, 0.0, 0.0);
        let before = camera.project(p, W, H).unwrap();
        camera.pan(DVec2::new(40.0, 25.0), H);
        let after = camera.project(p, W, H).unwrap();
        let moved = after - before;
        assert!((moved - DVec2::new(40.0, 25.0)).length() < 0.5, "{moved:?}");
    }

    #[test]
    fn frame_fits_a_sphere() {
        let mut camera = Camera::default();
        camera.frame(DVec3::new(10.0, 20.0, 30.0), 50.0);
        assert_eq!(camera.target, DVec3::new(10.0, 20.0, 30.0));
        let edge = camera.target + camera.right_up().1 * 50.0;
        let p = camera.project(edge, W, H).unwrap();
        assert!(p.y.abs() <= H / 2.0 + 1.0, "{p:?}");
    }

    #[test]
    fn a_long_box_fills_the_view_and_stays_inside() {
        let (lo, hi) = (
            DVec3::new(0.0, -20.0, 300.0),
            DVec3::new(600.0, 20.0, 340.0),
        );
        for ortho in [false, true] {
            for view in [
                StandardView::Front,
                StandardView::Top,
                StandardView::Isometric,
            ] {
                let mut camera = Camera::default();
                if ortho {
                    camera.toggle_projection();
                }
                camera.set_view(view);
                camera.frame_box(lo, hi, W / H);
                let mut most = 0.0f64;
                for k in 0..8 {
                    let pick = |bit: i32, a: f64, b: f64| if k & bit == 0 { a } else { b };
                    let p = DVec3::new(
                        pick(1, lo.x, hi.x),
                        pick(2, lo.y, hi.y),
                        pick(4, lo.z, hi.z),
                    );
                    let at = camera.project(p, W, H).unwrap();
                    most = most.max(at.x.abs() / (W / 2.0)).max(at.y.abs() / (H / 2.0));
                }
                assert!((0.6..1.0).contains(&most), "{view:?} {ortho}: {most}");
            }
        }
    }

    #[test]
    fn bad_zoom_is_ignored() {
        let mut camera = Camera::default();
        let before = camera;
        camera.zoom(f64::NAN, DVec2::ZERO, H);
        camera.zoom(0.0, DVec2::ZERO, H);
        assert_eq!(camera, before);
    }

    #[test]
    fn turning_round_a_point_keeps_it_on_screen_and_flights_end_where_asked() {
        let mut camera = Camera::default();
        camera.frame(DVec3::ZERO, 50.0);
        let pivot = DVec3::new(10.0, -5.0, 3.0);
        let before = camera.project(pivot, 800.0, 600.0).unwrap();
        camera.orbit_about(pivot, DVec2::new(40.0, 25.0));
        let after = camera.project(pivot, 800.0, 600.0).unwrap();
        assert!(before.distance(after) < 1e-6, "{before} {after}");
        let mut to = camera;
        to.set_view(StandardView::Top);
        let end = camera.toward(&to, 1.0);
        assert!((end.pitch - to.pitch).abs() < 1e-12);
        assert!(
            (end.yaw - to.yaw)
                .rem_euclid(std::f64::consts::TAU)
                .min(1.0)
                < 1e-9
                || (to.yaw - end.yaw).rem_euclid(std::f64::consts::TAU) < 1e-9
        );
        assert_eq!(camera.toward(&to, 0.0).target, camera.target);
    }

    #[test]
    fn looking_down_or_up_keeps_x_to_the_right() {
        for normal in [DVec3::Z, DVec3::NEG_Z] {
            let mut camera = Camera::default();
            camera.look_along(normal);
            let (right, _) = camera.right_up();
            assert!(right.distance(DVec3::X) < 1e-4, "{normal}: {right}");
        }
    }
}
