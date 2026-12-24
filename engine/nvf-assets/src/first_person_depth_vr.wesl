// first_person_depth.wesl in VR (nif_material.rs `TRUE_FIRST_PERSON_DEPTH`): the hands and
// what they hold are drawn at their true depth, so a wall hides a hand pushed into it and a
// held object hides the fingers behind it, as in FNVVR Reborn [observed: its CHANGELOG,
// v0.10, `d3d9.vrHandsDepthTest`, on by default; vr_render_passes.cpp leaves out the depth
// clear before the first-person render]. Both eyes would see a hand drawn over a nearer
// wall at two depths at once.

// No depth is a first-person shape's: the passes that skip those (`d > 1 - share`) take the
// hands as any other thing in the world.
const FIRST_PERSON_DEPTH_SHARE: f32 = -1.0;

// OVER_THE_WORLD (nif_material.rs `NifSurface::over_world`): what a menu stands in the room
// before the player (the lock, the console's terminal) is in front of the world all the same, as
// Reborn clears the depth before it draws a menu's scene [observed: vr_menu_scenes.h
// `render`]. The nearest 1/64 of the range, as flat's.
fn squeeze(z: f32) -> f32 {
    @if(OVER_THE_WORLD) return 1.0 - 0.015625 * (1.0 - z);
    @if(!OVER_THE_WORLD) return z;
}

fn unsqueeze(d: f32) -> f32 {
    return d;
}
