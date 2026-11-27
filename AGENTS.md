# AGENTS.md

## Project

**OpenMeet GPUI** is the native desktop client for OpenMeet. It is built with [GPUI](https://gpui.rs/) (Zed's GPU-accelerated UI framework) and [GPUI Kit](https://gpui-kit.com/) (components, base behavior, themes, motion). Its job is to make the web meeting page (`../openmeet-client/src/pages/MeetingPage.vue`) feel the same and run faster.

This repository is a Git submodule of the `openmeet` workspace. The workspace's root `AGENTS.md` owns the shared product rules: the signaling contract, the SFU, and the Harbor design system. This file owns the rules for GPUI code.

Status: proof of concept. The meeting stage, its controls, and the local camera are real. Remote participants are simulated until signaling and WebRTC land.

## Commands

Project commands are Cargo aliases in `.cargo/config.toml`. Multi-step tasks live in `xtask/`, which embeds the installer builder ([cargo-packager](https://github.com/crabnebula-dev/cargo-packager), CrabNebula's fork of Tauri's bundler) so `Cargo.lock` pins it. Nothing needs a global install.

```sh
cargo dev                     # run from a debug build; GPUI's crates are still optimized ([profile.dev.package])
cargo start                   # run from a release build: use it for every performance claim
cargo verify                  # the gates: fmt check, clippy -D warnings on the workspace, tests
cargo bundle                  # installers for this OS into target/release/
cargo bundle macos            # .app + .dmg      (needs macOS)
cargo bundle windows          # NSIS .exe + MSI  (needs Windows with the MSVC toolchain)
cargo bundle linux            # .deb + AppImage  (needs Linux with GPUI's system libraries)
cargo ios                     # release build of the iOS app, installed and launched on the connected iPhone
cargo ios --debug             # the same with a debug build
```

Each installer builds on its own OS. GPUI links against the platform's graphics stack, so there is no cross build: build Windows and Linux installers on those systems or in CI. Packaging settings (product name, bundle ID, icons, macOS `Info.plist` and entitlements) are under `[package.metadata.packager]` in `Cargo.toml` and in `packaging/`.

The first build compiles GPUI and takes several minutes. macOS needs version 15 or later and the Xcode Command Line Tools. The bundled app asks for camera access for itself (`eu.openmeets.gpui`), so the camera usage string in `packaging/macos/Info.plist` is required. `cargo dev` and `cargo start` run from a terminal, so macOS asks for camera access for the terminal app instead. Local bundles are ad-hoc signed; distribution needs a Developer ID signature and notarization.

## iOS

`ios/` is the iOS build. GPUI runs on iOS only through [gpui-mobile](https://github.com/longbridge/gpui-mobile), which is pinned to an older GPUI stack (GPUI Kit `ae6a3fd`, `gpui-pre 0.3.10`) than the desktop app (GPUI Kit `0.11.0`, `gpui-pre 0.3.14`). One Cargo build cannot hold two GPUI versions, so `ios/` is a separate Cargo workspace. Keep these rules:

- The UI is shared, not copied. `ios/src/lib.rs` mounts the desktop crate's modules by `#[path]`. Put a platform difference in that shared source behind `cfg(target_os = "ios")`. Never fork a module into `ios/`.
- Write shared UI against the APIs that both stacks have. `cargo verify` checks only the desktop stack, so after you change shared UI, also build it with `cd ios && cargo build --target aarch64-apple-ios`.
- Known gaps on the mobile stack, with their `cfg(target_os = "ios")` fallbacks: there is no GPU-timed sprite animation (`TimedTransformation`), so the speaking pulse stays still and the glows animate through `with_animation` at 30 fps. There is no app asset source, so icons carry their SVG bytes (`assets::icon`, `assets::svg_asset`). There is no `surface()`, so the camera copies BGRA frames into `RenderImage`s.
- The Swift host in `ios/app/` (from gpui-mobile's example, Apache-2.0) embeds GPUI's view controller inside the safe area and drives frames with a `CADisplayLink`. `ios/app/project.yml` is the source of truth; the generated `.xcodeproj` is not committed. To sign with a different Apple team, set `IOS_DEVELOPMENT_TEAM`.
- gpui-mobile's iOS window is always opaque. A native `UIView` it inserts below GPUI, such as its camera preview, is not visible.

## Engineering approach

Work like a senior engineer on a framework that changes quickly:

- **Read the source, not your memory.** GPUI APIs move between snapshots. Before you write a call, read its signature in `~/.cargo/registry/src/*/gpui-pre-0.3.14`, `gpui-base-0.11.0`, and `gpui-component-0.11.0`. Do not translate a React, CSS, or old Zed example by analogy. The GPUI Kit guides are at `https://gpui-kit.com/llms-full.txt`; `/docs/coding-guides` is normative.
- **Compose before you build.** Use a GPUI Kit component (`Button`, `Avatar`, `Icon`, `Tooltip`, `Badge`, `Popover`, `DropdownMenu`, ...) before you write a custom `div`. A component brings focus, keyboard, disabled state, and accessibility. Extend the component's API instead of restyling its descendants.
- **Make the smallest change that fixes the root cause.** Keep changes focused. Report unrelated problems instead of fixing them silently.
- **Before you finish a change, name:** the owner of the behavior and of the presentation; the retained identity and its lifecycle; the pointer, keyboard, and focus contract; the layout and overflow owner; the theme tokens and any exceptions; and the test that fails if the behavior regresses.
- A change is complete when `cargo verify` passes and you have checked the behavior in the running app.

## Rendering model: immediate mode or retained mode

GPUI is hybrid. An `Entity<T>` is **retained**: it keeps state, subscriptions, and tasks across frames. The element tree that `render` returns is **immediate**: GPUI builds it again on every render pass and then discards it. **For every view, element, animation, and drawing, consider both modes and choose the one that does less work per displayed frame. Write a comment that gives the reason when the choice is not obvious.**

Choose with these rules:

| Situation | Choose | Why |
| --- | --- | --- |
| Value-like piece; the caller owns its state (button, name tag, chip) | `RenderOnce` + `#[derive(IntoElement)]` | No lifecycle cost. It is rebuilt only when its owner renders. |
| Persistent state, subscriptions, tasks, or its own invalidation (call stage, participant tile, camera feed) | `Entity<T>` that implements `Render` | It invalidates only its own path. Create it once with `cx.new` and store it. Never create one in `render`. |
| A stable, expensive subtree beside content that changes often | `entity.clone().cached(style)` | A clean cached view replays its last paint and skips `render`. Its outer box must come from `style`. |
| Content that changes every frame (video, level meters) | A small dedicated entity that is the only thing that calls `notify` per frame | Its notify also dirties its ancestors. Keep the ancestors' `render` thin, and put their stable children behind `.cached()`. |
| Decorative motion that only moves, scales, rotates, or fades an SVG | `svg().with_timed_transformation(...)` | The GPU advances it on the scene, with no render pass and no layout. This is the cheapest motion in GPUI. |
| Motion of layout properties (bounds, offsets, opacity of a subtree) | `gpui_kit::base::{transition, spring, Presence}` or `with_animation` | These cost a render pass per frame, but only while they move. Cap them with `with_max_fps` when full rate is not visible. |
| Small per-element state across frames | `window.use_keyed_state` | Element-local, keyed by a stable `ElementId`. |
| Long or unbounded collections | `v_virtual_list` / `uniform_list` | Builds only the visible range. |
| Custom drawing (corner masks, charts, waveforms) | `canvas()` or a custom `Element` with keyed caches | You control prepaint and paint. Key each cache on every geometry input, including `window.rem_size()`. |

Measure before you add a cache or claim a win. Use a release build, the window at its real size, and real data. GPUI Kit's `gpui-fps` HUD and the `profiler` feature report frame times. The `gpui-fast` feature on `gpui-kit` selects a different retained render and layout engine. Adopt it only when a release-build measurement shows a gain.

### Render-pass rules

- `render` is declarative: read state, derive presentation, compose elements. Put I/O, parsing, and mutation in named methods, event handlers, or tasks.
- Never mutate state or call `cx.notify()`, `window.refresh()`, or `window.request_animation_frame()` unconditionally from `render`. That makes a permanent redraw loop.
- Call `cx.notify()` once, after a coherent state change, on the narrowest entity whose output changed.
- Never keep `&mut Window`, `&mut App`, or `&mut Context<_>` beyond the call. Keep handles instead: `Entity`, `WeakEntity`, `FocusHandle`, scroll handles, domain IDs.

## State and ownership

- Put each piece of state in the narrowest owner that can keep it correct. Domain state goes in a model entity. Transient view state goes in the view that renders it.
- Prefer controlled components: pass the current value in, receive the requested change in a callback, update the owner, and notify. A callback reports intent. It does not hold a second copy of the state.
- A child that refers back to its parent uses `WeakEntity`. Store `Subscription` and recurring `Task` handles on their owner, for example `_subscriptions: Vec<Subscription>`, so that dropping the owner cancels them. Use `detach()` only for one-shot work that must finish on its own.
- Use `SharedString` for UI text that lives across frames.
- Use stable domain IDs for `ElementId`s and motion channels, for example `("tile", participant_id)`. Never use a list index for content that can reorder. Never generate an ID in `render`.

## Async and media threads

- Start async work from an event, a lifecycle method, or a named method. Inside a `cx.spawn` task, update entities through the `WeakEntity` and handle the error when the entity is gone.
- Platform threads (AVFoundation dispatch queues, decoder threads) never touch GPUI. They publish into a lock-protected "latest value" slot and wake the UI through a bounded channel of capacity 1. The UI task takes the newest value. Stale frames are dropped, never queued.
- Drive media redraws by frame arrival, never by a polling timer.

## Video rendering

- `src/camera/apple.rs` captures on macOS and iOS with one AVFoundation pipeline. On macOS, the camera delivers `CVPixelBuffer`s in `kCVPixelFormatType_420YpCbCr8BiPlanarFullRange`, and the view paints them with `surface()`. The Metal renderer samples the buffer's planes directly: no CPU copy and no texture upload. GPUI asserts that format, so set it in the capture output's `videoSettings`. Do mirroring and scaling in the capture pipeline (`AVCaptureConnection`), not per frame on the CPU.
- `surface()` ignores corner radii and element opacity. Round the video with a corner mask painted over it (`canvas` + `PathBuilder`, filled with the color behind the tile). Fade video in with a "curtain": an overlay in the tile color whose opacity animates to zero.
- The portable fallback, used on iOS, is `img(Arc<RenderImage>)` with BGRA frames. The capture queue does the copy, and the UI thread only swaps the frame in. Every new `RenderImage` takes space in the sprite atlas, so release the previous frame with `window.drop_image` (or `cx.drop_image`) when you replace it. A frame you do not release is a GPU memory leak.
- Do not render video that nobody sees. A tile that is off screen or has its camera off releases its frame source, like `ParticipantTile.vue` does.

## Styling: Harbor parity

- Colors, radii, and meeting-specific roles come only from `src/theme.rs`. It maps the web's Harbor tokens (`openmeet-client/src/assets/index.css`) to GPUI Kit's `Theme` and to the app's `HarborTheme` global. Use raw `rgb`/`hsla`/hex values only in `theme.rs`. Add a missing role to the theme instead of writing a literal at the call site.
- Size and space with GPUI's rem helpers (`p_2()`, `gap_3()`, `size_10()`, `text_sm()`). Use `px(...)` only for measured geometry or for a physical size that must not zoom, and write a comment that says why.
- Mirror the web components' structure and states. The participant tile has a 1.4rem radius, a 2px border that turns accent when the person speaks plus a 3px accent ring at 25% alpha, and the name tag at the bottom left on a dark scrim. The controls are round icon buttons in pill trays, the leave button uses the danger tone, and a muted mic or camera shows a red rim and icon. `ParticipantTile.vue`, `MeetingControls.vue`, and `VideoGrid.vue` are the references.
- An absolutely positioned element is placed against its **direct parent** (Taffy), not the nearest positioned ancestor as in CSS. Make it a direct child of the box it belongs to. A plain wrapper `div()` between them collapses to zero size and moves the element off screen.
- `ButtonCustomVariant` rests at a 20% tint of its `color`. For a solid control, set the resting fill with the instance style (`.bg(fill)`): the component applies the instance style last, and the variant's hover and active states still apply on top of it.
- Hover applies to pointers only. `h_flex` centers children on the cross axis and `v_flex` stretches them. Give a full-height column `h_full()`, or give the row `items_stretch()`. Put `min_w_0()`/`min_h_0()` on a flex child that must shrink.

## Motion

- Use the web's curves so both clients feel the same. All of them are in `src/motion.rs`. Layout reflow: 320 ms, ease-out-quint `cubic-bezier(0.22, 1, 0.36, 1)`. Fades: 200 ms. Controls slide by 1.25rem with a 220 ms fade and a 260 ms move. Loading ripple: 1.6 s rings, starting 0.35 s apart.
- Decide whether a new event can change the destination mid-flight. If it can, use a target-driven `transition` or `spring`. If the motion is a fixed playback, use `with_animation`, and give it a new ID (a generation counter) to replay it.
- Honor reduced motion. GPUI Kit's motion primitives and `with_animation` snap to their end state when `cx.reduce_motion()` is set. A custom clock checks it too. Every state must be clear without motion.
- Motion stops requesting frames when it settles. An idle meeting with the camera off should render nothing.

## Testing

Test at the lowest layer that can prove the behavior:

1. Plain unit tests for pure logic: grid layout, state transitions, formatting.
2. `#[gpui_kit::test]` with `TestAppContext` for entities, events, and subscriptions.
3. `VisualTestContext` for focus, keyboard, pointer, and rendered state.
4. A manual run of the app for camera capture, motion, and frame pacing. Report what you checked by hand separately from what the tests cover.

In a test module, import names explicitly instead of `use super::*`. When the parent module glob-imports `gpui_kit::*`, the glob brings in GPUI's own `test` attribute, which shadows the built-in `#[test]` and fails with "recursion limit reached while expanding `#[test]`".

## Repository mechanics

- Commit here first, then commit the updated submodule pointer in the root `openmeet` repository. Use the same branch name in both.
- Commit messages use Conventional Commits with a scope, for example `feat(meeting): ...`, `fix(camera): ...`.
- Use the configured git identity only. Do not add AI attribution, co-author trailers, or "generated with" lines to commits or PRs.
- Ask before you push or open a PR.
