# Foveated rendering in VR: the plan

A plan, built in phases [design, the fork owner 2026-12-23: "a plan to add actual foveated rendering (not
foveated VRS) … a better overall visual experience at the same GPU load"]. Phase 0 (the
measuring), phase 1 (a fixed middle, without an upscaler) and phase 3 (FSR and DLSS in it) are
done: the VR tab's Foveated rendering, off by default. What they are and what they cost: "Phase
1, as built" and "Phase 3, as built". The rest of this note is the plan.

**The idea.** Each eye is drawn twice: the whole field of view at a low pixel density, and a
small part of it, where the player looks, at a high one. The two are shown as one picture. The
pixels saved at the edges are spent in the middle. This is not variable-rate shading: the edge
is really drawn into a smaller image, so every pass that costs by the pixel gets cheaper
(prepass, shading, transparency, fog, water, bloom, tone mapping, the upscaler), not the
fragment shader alone.

**What it is for.** The same GPU time as today with a visibly sharper middle. Not more frames:
where the CPU is what holds the frame up, foveation makes that worse (see "What it costs").

## The platform, as measured

- SteamVR's OpenXR runtime on the fork owner's PC offers one view configuration, plain stereo. It has
  no `XR_VARJO_quad_views`, no foveated-inset configuration, no `XR_FB_foveation*` and no
  `XR_META_foveation_eye_tracked` [observed: 2026-12-23, SteamVR build 1796954977, the null
  headset; 43 extensions listed]. So the two pictures of an eye are ours to make and to join.
- A free layer adds quad views on top of SteamVR: Quad-Views-Foveated (MIT licence; version 2.0
  of 2026-12-20 takes Vulkan too, and comes as a DLL a game can ship) [documented: its README
  and release notes, read 2026-12-24, not run]. This game talks to SteamVR's runtime directly,
  without the loader, so such a layer never loads by itself. It joins the four pictures and
  finds the gaze; the four pictures are still drawn, and paid for, by the game.
- It does offer `XR_EXT_eye_gaze_interaction` and 16 composition layers [observed: same]. The
  null headset reports no eye tracker, so the gaze itself has to be tried in the headset.
- wgpu 30 has no shading-rate or density-map feature, but it has multiview (`MULTIVIEW`, draws
  into all layers of a texture array at once) [observed: wgpu-types 30.0.1 `features.rs`].
- Valve lists the density-map extensions for its headset's own (standalone) runtime
  [documented: partner.steamgames.com, Steam Frame, "Custom Engines"]. Should they reach PC
  apps later, they would not replace this plan: they are the kind of foveation the fork owner does
  not want.

## Ways to do it

| Way | For | Against | |
|---|---|---|---|
| Two cameras an eye, joined by us | Works on every runtime. The eyes are ordinary Bevy cameras already, so the upscalers, fog and water take a third and fourth. Density is free in both parts. | Two more views for the CPU to sort and submit. | **chosen** |
| Quad views from Quad-Views-Foveated's DLL | It joins the pictures and moves the inset, and works with Vulkan. | The same two extra views. Another project's binary between the game and SteamVR, new for Vulkan (2026-12-20); the interface pictures and the late upscaler would have to go through it. | its method is taken, not its DLL (see "Joining the pictures") |
| Leave out pixels of the edge (radial density mask) | No extra view, no CPU cost: the hidden-area occluder already does the like. | A fixed half density, a filter to fill the holes, and holes break the temporal upscalers' history. | fallback, if the CPU cost sinks the first way |
| One camera with a bent projection | One view. | A rasteriser draws straight edges; big triangles would bend wrongly. | no |
| Shading rate or density maps | Cheapest to build. | Not wanted; not in wgpu; saves only shading. | no |

## What it costs, what it gives

Measured with a throwaway patch: two more cameras, each ±30° about the eye's axis, drawn into
images nobody was shown [observed: rig 2026-12-23, RTX 4070 SUPER, Goodsprings, null headset at
100 Hz, no upscaler unless named, one run of 20 s each; GPU time of the whole frame, both eyes].
"Middle" is the density there against native 2160², by the line, for a field of view of 110°.

| Drawn for each eye | GPU | Middle | Edge |
|---|---|---|---|
| whole 1080² | 3.4 ms | 0.5 | 0.5 |
| **whole 2160²** (the budget to match) | **7.4 ms** | 1 | 1 |
| whole 3024² | 14.2 ms | 1.4 | 1.4 |
| whole 1080² + inset 256² (what the views alone cost) | 4.9 ms | – | 0.5 |
| **whole 1080² + inset 1344²** | **6.8 ms** | **1.5** | 0.5 |
| whole 1080² + inset 1764² | 9.2 ms | 2.0 | 0.5 |
| whole 1512² + inset 1764² | 11.4 ms | 2.0 | 0.7 |
| whole 3024² with DLSS Performance (drawn 1512²) | 6.5 ms | 1.4, rebuilt | 1.4, rebuilt |
| whole 3024² with DLSS Ultra Performance (drawn 1008²) | 5.6 ms | 1.4, rebuilt | 1.4, rebuilt |

What follows from it:

- **It works, by less than the pixels promise.** By pixels alone the 2.0 middle would cost what
  2160² costs. In fact 7.4 ms buy about 1.65 (an inset near 1460², between two measured rows).
- **The loss is geometry, not pixels.** Two more views cost 1.5 ms before they have any size: the
  prepass (+0.4 ms) and the opaque pass (+0.55 ms) go through the same meshes again. The shadow
  maps are shared already. So phase 4 is where the gain is made, not a tidying-up at the end.
- **CPU: up to 1 ms more on the main thread and 2 ms on the render thread** in the most crowded
  place. At 90 Hz it fits, narrowly: see the next section.
- **DLSS is the rival to beat, and native foveation does not clearly beat it.** DLSS Performance at
  3024² costs less than the 1.5 middle and has the finer edge too. What foveation adds is real
  samples instead of rebuilt ones, and that is worth most to text, wire and distant foliage.
- **Together they should win.** DLSS costs by the pixels it puts out, 0.14 ms a megapixel for both
  eyes here. A whole 1080² and an inset of 1764², both with DLSS, put out 8.6 megapixels instead
  of 18.3. That comes to about 6.3 ms for a 2.0 middle, against 6.5 ms for 1.4 [hypothesis: added
  up from the rows above, not run]. Phase 3 is therefore the goal, and phase 1 only the way there.

With eye tracking the inset can shrink to ±20°: the same 1344² is then a 2.4 middle.

### The crowded places, and culling the inset by its own frustum

Phase 0, a throwaway patch on `93b8f30d4` that changed the case every 3 s within one run (no
insets; insets culled by the eye's whole frustum; insets culled by their own part of it), 3 or 4
rounds, every other one backwards [observed: rig 2026-12-24, optimized build, whole picture
1080², no upscaler, null headset, medians]. "CPU" is the time of one frame on that thread without
its waiting; "+" is against no insets in the same round, the mean of the rounds.

| Place (objects an eye sees) | Main thread | Two more views | culled | Render thread | Two more views | culled |
|---|---|---|---|---|---|---|
| Goodsprings (1232) | 7.8 ms | +0.1 | +0.3 | 4.3 ms | +0.95 | +0.9 |
| Freeside, south gate (1313), two runs | 7.7, 8.5 ms | +0.7, +0.3 | +0.7, +0.3 | 3.9, 4.4 ms | +1.0, +1.1 | +0.95, +0.95 |
| The Strip by the Tops, day (2015) | 7.7 ms | +0.7 | +0.8 | 4.9 ms | +1.4 | +1.4 |
| **The Strip by Gomorrah, night (2965)**, three runs | 7.9, 7.9, 8.5 ms | +1.3, +0.9, +0.75 | +0.8, +0.7, +0.7 | 5.5, 5.4, 5.9 ms | +2.3, +1.9, +2.0 | +1.85, +1.35 (±20°), +1.85 |

From one run to the next the level moves by up to 0.8 ms and the extra by up to 0.5 ms, and two
cases that ought to be equal came out 0.35 ms apart: smaller differences say nothing.

| GPU, both eyes | whole 1080² | + inset 1344² | the same, culled | whole 2160² |
|---|---|---|---|---|
| Freeside, south gate | 3.6 ms | 7.0 ms | 7.0 ms | 8.0 ms |
| The Strip by Gomorrah, night | 2.6 ms | 6.35 ms | 6.25 ms | 7.5 ms |

- **The rule for stopping is not met at 90 Hz.** On the Strip at night the main thread goes from
  7.9–8.5 ms to 8.7–9.2 ms (culled: 8.6–9.0) and the render thread, which works beside it, from
  5.4–5.9 ms to 7.3–7.9 ms (culled: 6.8–7.6), of 11.1 ms.
- **But the reserve shrinks.** Frames longer than 11.1 ms there: 0.5 to 4 % without insets, 6 to 25 %
  with them, 6 to 17 % with them culled. The null headset does not hold frames back to its rate
  (9.4 ms a frame at 90 Hz), so refreshes really missed cannot be counted on the rig. At 120 Hz
  (8.3 ms) the Strip has no room even without foveation.
- **Culling the inset by its own frustum does not cure it.** It takes 0.15 to 0.5 ms from the
  render thread on the Strip at night, at most 0.1 ms from the GPU there, and next to nothing
  elsewhere. The reason is that it leaves so much: ±30° still holds 66 % of the eye's objects in
  Goodsprings and Freeside and 75 to 82 % on the Strip, ±20° still 67 % there. Objects never
  culled by the frustum (particles) and objects with wide bounds are the likely cause
  [hypothesis: not counted by kind]. It is worth keeping, being a dozen lines; the gain has to
  come from phase 4.
- The two eyes' own tighter frusta gain nothing on the rig: the null headset's field of view is
  symmetric. What they gain with a real headset's is open.
- **The GPU gain holds in the crowded places:** the 1.5 middle costs 1.0 to 1.2 ms less than the
  whole 2160² there, against 0.6 ms in Goodsprings.

## Phase 1, as built

`vr/fovea.rs` and `fovea_join.wgsl`; the row `vr-foveation`, Off or Fixed.

- Each whole eye draws at 0.4 of the eye image's side (`Shape`, the edge density
  Quad-Views-Foveated takes by default), a second camera (`VrInset`) the part within 30° of the
  lens axis at the eye image's own density, with a guard band of 32 pixels. At 3024² an eye that is
  1210² and 1810²: 52 % of the pixels. The middle's rectangle lies on whole pixels of the eye's
  image, so at full density the join copies it texel by texel. The last 3° fade.
- The join is one pass after the later camera of an eye, into the runtime's image. The whole
  picture is enlarged with a Catmull-Rom filter. No code of Quad-Views-Foveated is in it.
- `VrEye` stays the whole eye's camera and `VrInset` is a component of its own: the hidden
  area, the Pip-Boy's readiness and the preview look for whole eyes only. (The plan had one
  `VrView` list for both.)
- An upscaler the player has chosen was set aside while the mode was on; since phase 3 only
  those that cannot run last are (SGSR 2, Bilinear, MetalFX). The eyes take the temporal filter
  in its place; without an upscaler they keep the player's own anti-aliasing.
- Two faults of the eyes' found on the way and put right for every VR run: the temporal
  filter followed the monitor's camera only (its pose, its field of view), so in a headset it
  looked for the last frame in the wrong place; and a graphics choice switched off in the
  headset stayed on in the eyes until the next start.

**Do the parts line up?** Measured on the pictures themselves, read back from the GPU
(`NVF_VR_TEST_FOVEA_SHOT`): the middle's picture averaged down to the whole one's pixels, 36
blocks each matched to a fraction of a pixel. The measure was tried first on made-up pictures
with a known shift, which it found to within 0.04 pixels. In pixels of the eye's image, the
worse eye [observed: rig 2026-12-24, null headset, one to six frames a place]:

| Place | Median | 9 of 10 blocks under | Worst block |
|---|---|---|---|
| Goodsprings, day | 0.07 | 0.18 | 0.38 |
| the same, the head turning up to 40° a second | 0.09 | 0.28 | 0.41 |
| the same at 2160², with a round lens mask | 0.10 | 0.29 | 0.42 |
| The saloon's back room, a wall and a door close by | 0.06 | 0.12 | 0.14 |
| Freeside, 4x multisampling in place of the temporal filter | 0.07 | 0.22 | 0.48 |
| The Strip at night | 0.09 | 0.22 | 0.37 |
| The doctor's hallway, five seconds after the load | 0.16 | 0.26 | 0.64 |

The null headset's eyes are symmetric; for a real headset's lopsided ones the projection itself
is tested (`a_point_falls_on_the_same_place_of_the_joined_picture_in_both`: under 0.05 pixels,
from 6 to 250,000 units away). The tinted middle (`NVF_VR_FOVEA_TINT=1`) shows edges and
wires running straight through the fade in both eyes.

**What it costs** at 3024² an eye against the whole eye drawn natively with the temporal filter
and against DLSS, two runs each, the second in the opposite order [observed: rig 2026-12-24, RTX
4070 SUPER, optimized build, null headset, shadows on Quality; medians of 12 s]. GPU is the
whole frame, both eyes; "late" the share of frames longer than 11.1 ms, a refresh at 90 Hz (the
null headset does not hold frames back, so refreshes really missed cannot be counted).

| Place | Fixed middle | DLSS Ultra Performance | DLSS Performance | Native |
|---|---|---|---|---|
| Goodsprings | 9.2, 9.3 ms | 6.8, 7.0 ms | 8.0, 8.1 ms | 11.6, 11.6 ms |
| Freeside, south gate | 8.8, 9.1 ms | 6.5, 6.5 ms | 7.7, 8.1 ms | 13.2, 13.1 ms |
| The Strip by Gomorrah, night | 7.6, 8.5 ms | 6.4, 6.0 ms | 7.5, 7.8 ms | 12.8, 13.2 ms |
| late, all three places | 9 to 47 % | 3 to 15 % | 2 to 37 % | 100 % |

- Against native it saves 2.3 to 5.2 ms (a fifth to two fifths) with the same pixels in the
  middle. The join is 0.44 ms of it.
- Against DLSS it costs more: 1.2 to 2.6 ms more than Ultra Performance, 0.1 to 1.2 ms more than
  Performance. As phase 0 said, the mode alone is no gain for who plays with DLSS; the two
  together (phase 3) are what may be one.
- It does not hold 90 Hz everywhere on this PC at 3024² an eye.

**Still to do.** It has not been looked at in a headset. Behind an open menu the middle is blurred
less than the edge: the blur's radius is a part of the picture's height (`imagespace_blur.wesl`),
and the middle's picture is shorter. That is phase 2's, with the other passes in its table.

## Phase 3, as built

FSR and DLSS upscale all four pictures, each by itself and last, as they do a whole eye
(`LateUpscale`), each with a history and, for DLSS, a viewport of its own (0 to 3, the most
`dlss/win.rs` makes). The join reads what they put out.

- The two parts take other modes than the player's (`fovea.rs` `split`), chosen so that both
  together cost about what the player's mode costs over the whole eye:

| The player's mode | Edges (half the eye image's side) | Middle | Its half angle |
|---|---|---|---|
| Ultra Performance | Performance | Performance | 25° |
| Performance | Performance | Quality | 30° |
| Balanced | Performance | Native AA | 25° |
| Quality | Performance | Native AA | 30° |
| Native AA | Quality | Native AA | 30° |

- `OptimalSizes` (dlss/sizing.rs) kept the answer for one size only. It keeps four now, or the
  views would have driven out each other's.
- The upscalers were told the angle of the whole frustum for a camera that draws a part of it.
  They get the part's own now (`prep.rs` `seen_fov`). It matters to FSR, which tells newly
  uncovered ground by it, and to a real headset's lopsided eyes without foveation as well.

**Is the middle sharper at the same GPU time?** Yes, which is the plan's question. Fine detail
(what a blur of 1.5 pixels takes away) in the middle of the left eye, correlated with a
reference drawn at four times the pixels; 100 % is the reference itself, the mean of four frames.
The measure was tried first on a made-up picture: drawn at half the size it gives 58 %, at a
third 33 % [observed: rig 2026-12-24, 3024² an eye, null headset, head still]:

| Middle of the eye | Freeside, south gate | The doctor's house |
|---|---|---|
| DLSS Ultra Performance | 41 % | 49 % |
| **the same, foveated** | **57 %** | **70 %** |
| DLSS Performance | 57 % | 70 % |
| **the same, foveated** | **67 %** | **82 %** |
| DLSS Quality | 65 % | 81 % |
| **the same, foveated** (Native AA in the middle) | **75 %** | **91 %** |
| native, temporal filter | 82 % | 96 % |

(In Freeside dust and people move, so frames of the reference agree among themselves to 68 %
only; the order of the rows is what counts there.)

What it costs, optimized build, medians of 6 s, two runs, the second in the opposite order
[observed: rig 2026-12-24, RTX 4070 SUPER]. "Late" is the share of frames longer than 11.1 ms:

| | Goodsprings | Freeside | The Strip, night | Frame time | Late |
|---|---|---|---|---|---|
| DLSS Ultra Performance | 6.6, 6.7 ms | 6.2, 6.1 ms | 6.0, 6.0 ms | 8.1 to 8.8 ms | 0 to 1 % |
| the same, foveated | 7.2, 7.2 ms | 5.9, 6.2 ms | 6.3, 6.0 ms | 8.8 to 9.6 ms | 0 to 4 % |
| DLSS Performance | 7.8, 7.8 ms | 7.4, 7.5 ms | 7.1, 7.1 ms | 8.7 to 9.3 ms | 0 to 5 % |
| the same, foveated | 8.2, 8.3 ms | 7.6, 7.4 ms | 7.5, 7.6 ms | 9.1 to 10.0 ms | 1 to 8 % |

In Freeside, one run each: Balanced 8.4 ms, foveated 8.0; Quality 9.6 ms, foveated 9.6, both late
in 58 to 67 % of the frames.

- The GPU pays from 0.3 ms less to 0.6 ms more than for the player's mode. It is still less than
  the mode costs whose middle it has: Ultra Performance's against Performance in all three
  places, Performance's against Quality in Freeside, the only place Quality was run.
- **The edges pay for it.** Beyond 32° from the middle, correlated with the native picture: 39 %
  in Freeside and 55 % in the house, against 50 % and 68 % for Ultra Performance over the whole
  eye and 60 % and 82 % for Performance. Whether that shows through the lenses only a headset
  can tell.
- **The processor pays too:** frames are up to 1.2 ms longer, most on the Strip. With this
  processor that is now the nearer limit at 90 Hz, and phase 4's work.

**The seam.** Measured as in phase 1, on blocks that lie at the seam, in pixels of the eye's
image. The edge's picture is upscaled from a quarter of the eye image's side here, so one pixel
drawn there is four of these:

| | Median | 9 of 10 under | Worst |
|---|---|---|---|
| DLSS, Goodsprings, still | 0.13 | 0.34 | 0.97 |
| DLSS, the head turning up to 40° a second | 0.08 | 0.30 | 0.64 |
| DLSS, the doctor's house, turning | 0.07 | 0.40 | 2.29 |
| FSR, Goodsprings, still | 0.18 | 0.46 | 1.41 |
| FSR, turning | 0.22 | 0.55 | 1.20 |
| FSR, the doctor's house, turning | 0.25 | 0.73 | 1.55 |

The worst blocks are single ones that lie apart from their neighbours. A picture that trailed the
other by one frame would lie about 15 pixels off at that speed, and the median shift was under
0.06 with DLSS and 0.15 with FSR. In Goodsprings the brightness of the two parts differs by 1.6 to 1.7 % still
and 1.7 to 1.9 % turning (FSR 2.0 to 2.2 and 2.1 to 2.4), and no trail is to be seen in the
pictures. FSR shows stairs on slanted edges outside the middle while the head turns; DLSS does
not.

Also looked at: every change between foveated, plain, DLSS, FSR, SGSR 2 and another mode from
the pause menu, the main menu, the Pip-Boy on the wrist and a round lens mask.

## Design

### The views

- `VrEye(i)` stays the whole-view camera, `VrInset(i)` is the middle's. For the upscalers what
  counted to two counts to four: the images the eyes draw into (`EyeImages`),
  `LATE_RENDER_SIZES` (upscaler/prep.rs), `DlssViewport` (0 to 3).
- An inset has **the eye's own pose**. Only its rectangle in the eye's tangent space differs. A
  pose of its own would shift near things against the edge picture.
- The rectangle is a `SubCameraView` of the same full frustum the eye uses (`eye_frustum`), so
  everything that reads the field of view (level of detail, fog, line widths) decides alike in
  both parts, and no object changes its detail at the seam.
- **Culling needs its own frustum.** Bevy's `update_frusta` builds the frustum from the
  projection and ignores the sub-view [observed: bevy_camera 0.20.1 `visibility/mod.rs`
  `update_frusta`, `projection.rs` `compute_frustum`]. Left alone, the inset would submit
  everything the whole eye sees, for a sixth of the picture. A system between `UpdateFrusta` and
  `CheckVisibility` writes the sub-view's planes for insets (`fovea.rs` `inset_frusta`: a small
  gain, see above). The two eyes could have the same: with a real headset they cull with a
  wider, symmetric frustum today.
- Shared, as between the eyes now: the sun's shadow maps and the measured exposure come from the
  left whole view (`ShadowDonorView`, `AutoExposureSharing::Donor`), the three others receive.

### Joining the pictures

Decided 2026-12-24 for the second, without a spike:

1. **Two projection layers** [documented: OpenXR 1.0 §10.6, a projection layer's view carries its
   own field of view and image rectangle]: the whole picture below, the inset over it with its
   edge faded by alpha. Each picture is resampled once, by the compositor, and there is no big
   image to fill. Open: whether SteamVR keeps the inset's density or squeezes all layers into
   one image of the headset's size first, and whether both reproject alike. **Not taken:**
   Quad-Views-Foveated joins into one stereo layer because more projection layers can make the
   runtime's reprojection dearer or switch it off [documented: its wiki].
2. **One image an eye**, our own pass (`late_blit` extended): the whole picture enlarged with a
   smooth filter, the inset over it. **Taken.** The image must have the inset's density
   everywhere: about 0.4 ms at 3024 a side, and one more resampling. Quad-Views-Foveated does
   the same, and its author gives under 0.2 ms for it [documented: its README]. Its edge blend,
   light sharpening after the enlargement, and the inset's following of the gaze (a dead zone,
   then a slower follow) can be taken over under its MIT licence, with its notice.

The fade is 2 to 3 degrees wide. The inset is drawn that much larger than it is shown sharp, plus
a guard band of 32 pixels for passes that read their neighbours (ambient occlusion, refraction,
sharpening).

### One look on both sides of the seam

A seam is seen when the two pictures differ in anything but sharpness. Each of these is a check
of its own in phase 2:

| Pass | Trouble | Answer |
|---|---|---|
| Exposure | Two measurements | One donor, as above |
| Blur behind menus, drugs' and wounds' blur, depth of field | Radius is a part of the picture's height, and the inset's is shorter (seen in phase 1) | The eye's height for both |
| Bloom and light glow | Its width follows the image; a lamp outside the inset gives it no glow | Computed on the whole picture only; the inset adds that result, sampled at its own rectangle |
| Ambient occlusion | Radius in pixels or cut off at the edge | World-space radius (check), guard band |
| Vignette, grain, picture-tube and underwater effects | Read the image's own 0 to 1 coordinates | The eye's coordinates through the view's rectangle |
| Refraction, water | Read the screen beside them | Guard band; else the whole picture |
| Foliage and wire edges, texture mip levels | Differ with density | Per-view mip bias from its density; alpha edges are the known risk |
| Hidden area, blood on the lens, scope lens, binoculars, camera screen | On the eye's own layer | The inset takes the eye's layer |

The whole picture is **not** cut out under the inset at first. That wastes the edge density's
worth of pixels there, and in return bloom, exposure, the fade and a freshly moved inset always
have a full picture under them. Cutting it out is a later saving.

### Anti-aliasing and upscaling

- The inset runs DLAA, FSR's native mode or the game's temporal filter at full density. The
  whole picture runs the player's upscaler at its cheapest useful setting, or the plain
  temporal filter: `late_targets` already sizes an image per view.
- Each view keeps a history of its own. Motion vectors come from each camera's own previous
  matrices, sub-view included, so an inset that moves keeps the history of what it still covers.
- The inset's rectangle moves in whole pixels of its own density. Else every move resamples the
  history and blurs it.
- After a jump of more than half its width the history is reset, and for the 3 to 4 frames it
  takes to settle the fade shows more of the whole picture.

### Where the inset goes

- **Fixed** (every headset): centred on the lens axis from the eye's own field of view, not on
  the image's middle. Half-angle 30°: eyes turn 15° to 20° before the head follows.
- **Eye-tracked** (`XR_EXT_eye_gaze_interaction`): the gaze ray at the frame's predicted display
  time gives one point; half-angle 18° to 20° covers sharp vision, the tracker's error and the
  way the eye moves while a streamed frame travels. It stays put while the gaze is in its inner
  half. A lost gaze (blink) holds it for 0.3 s and then lets it go back to the middle, larger.
- On the fork owner's headset the gaze reaches a PC game only if SteamVR is allowed to share it. The
  settings row must say when it gets none, not silently stay fixed.

### Settings

Settings › VR: `Foveated rendering` Off / Fixed / Eye-tracked; `Centre sharpness` 100 % to
200 %; `Edge resolution` 30 % to 70 %. Off is the default until phase 6 has passed. Later a
`Keep the frame rate` switch that moves the centre's density with the GPU's time.

## Phases

Each ends in something to look at and a rule for stopping.

| # | Work | Done when | Stop when |
|---|---|---|---|
| 0 | **Done 2026-12-24, not stopped.** Spikes, thrown away: (a) two projection layers with a test pattern (dropped, see "Joining the pictures"); (b) the cost of two more views; (c) the sub-view frustum | (b) and (c) in ms in this note | two more views cost more CPU than the headset's rate leaves in the crowded places and (c) does not cure it: take the density mask instead |
| 1 | **Done 2026-12-24** ("Phase 1, as built"). Fixed inset, no upscaler, temporal filter, joined | a debug tint shows the parts line up to under a pixel at the seam, near and far, both eyes | |
| 2 | One look: the table above, a line at a time | with both parts at the same density, the joined picture and the plain one differ by no more than two plain runs do, in six scenes (day, night, interior with lamps, water, foliage, scope) | bloom or fog cannot be shared without redoing them |
| 3 | **Done 2026-12-24, not stopped** ("Phase 3, as built"). Upscalers a view | FSR and DLSS in all four views, no ghosting at the seam in a turning view | at equal GPU time it is no sharper in the middle than DLSS on the whole eye: the plan ends here |
| 4 | Cost (its CPU half may come right after phase 1, since phase 0 found the reserve narrow): cull the inset from the whole view's list, share light clusters, leave out of the whole view what lies wholly in the inset | two more views cost under 0.8 ms GPU (1.5 now) and under 0.5 ms on the main and 1 ms on the render thread on the Strip at night (0.7 to 1.3 and 1.9 to 2.3 now) | |
| 5 | Eye tracking | inset follows the gaze in the headset; blink and lost gaze handled | the gaze arrives too late to hide the seam: fixed only |
| 6 | Settings, balance, defaults | see "How it is judged" | |
| 7 | Later: all four parts in one pass (multiview, equal image sizes) | | only if the CPU still holds the frame |

## How it is judged

1. **Equal GPU time.** The comparison is never "foveated against native" alone. The rival is what
   the player has now: the whole eye at the same GPU milliseconds, native **and** with DLSS or
   FSR. An upscaler is itself a way of spending fewer pixels, and foveation is worth its trouble
   only where it beats that.
2. **On the rig:** GPU and CPU time in the same five places as the settings matrix, three runs
   each; the inset's sharpness against a reference drawn at four times the pixels.
3. **In the headset, by the fork owner,** as the rig cannot judge it: A/B on one button, not told
   which is on. Is text and distant detail clearer in the middle? Does the edge shimmer, or the
   seam show, when looking off-centre and when turning? One "yes, the seam" fails phase 2 or 5.
4. **Default on** only for GPU-bound play. The mode is left off, with one log line, when the CPU
   is what holds the frame.

## Known unknowns

- Missed refreshes with a real headset, whose runtime, stream and compositor take CPU time too.
- Which objects the inset still lists that it does not show.
- The real gaze latency over the headset's stream.
- Shimmer of thin geometry at half density. The temporal filter hides much of it at 2160; at the
  edge's density nobody has looked yet.
- An earlier inset in the Direct3D 9 mod lost: GPU span 2.5 to between 5 and 10 ms, CPU 5.9 to
  between 7.5 and 8.9 ms [observed: the fork owner's fork, rig, 2026-12-12]. That game was held by
  its CPU and re-issued every draw. NVForever draws in batches on the GPU, but the lesson stands:
  measure first (phase 0).

## Sources

- [Quad-Views-Foveated](https://github.com/mbucchia/Quad-Views-Foveated): how it joins the pictures, its default sizes and its gaze code (MIT)
- [OpenXR view configurations](https://registry.khronos.org/OpenXR/specs/1.1/man/html/XrViewConfigurationType.html)
- [Varjo: OpenXR graphics, quad views](https://developer.varjo.com/docs/openxr/graphics)
- [Meta: stereo with a foveated inset](https://developers.meta.com/vr/documentation/native/android/os-stereo-with-foveated-inset/)
- [Valve: Steam Frame, custom engines](https://partner.steamgames.com/doc/steamhardware/steamframe/engines/custom)
- Quad views' CPU cost in another game: [DCS forum](https://forum.dcs.world/topic/344364-quad-views-and-g2/)
