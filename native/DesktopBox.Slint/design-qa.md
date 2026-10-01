# Menu redesign QA · 2026-10-01

Scope: the menu's Slint-rendered UI, theme states, input page and short-viewport layout. This is an intentional redesign using the accepted box's visual language, not a pixel-for-pixel clone of the old menu. It is not a live Windows desktop / DWM audit.

## Visual evidence

- Source visual truth: `C:/Users/ADMINI~1/AppData/Local/Temp/codex-clipboard-34ccf8a3-542e-49ea-92c3-f573ff8b62a6.png` (user's old menu, 200×350 physical pixels; capture DPI unknown).
- Box language reference: `runtime-menu/release/box-solid.png` (440×350 physical pixels / DIP at the current 96 DPI).
- Implementation: `runtime-menu/release/menu-solid.png`, `menu-acrylic-96.png`, `rename-visible.png`, `menu-short-bottom.png`, `menu-about.png`.
- Full comparison input, opened and inspected together: `runtime-menu/release/comparison-full.png`. All constituent images are labelled, unscaled and composited against a neutral background, not represented as identical viewports.
- Focused comparison input, opened and inspected: `runtime-menu/release/comparison-details.png` (input/actions, short menu, About/exit). Small text and buttons are readable at original density.
- Viewports: menu 288×648 pixels/DIP (desired 288×660, clamped to work area with 12 DIP inset), rename 288×188, short menu 288×380, About 288×320. Current renderer scale = 1; no down/up-sampling. Earlier 150% migration samples are not substituted for this run.
- States: solid with disabled blur; acrylic with actual Composition property 0 and 96; text supplied via own callback; folded owner; short viewport scrolled; About; closed and rebound to the second box.

The renderer snapshots do **not** include the separate Windows Composition backdrop HWND. The `GPU blur 96*` panel confirms the content/tint state only; actual effect-property checks independently confirm `Blur.BlurAmount`. Desktop blur quality, underlying scene visibility and click-through cannot be visually inferred from these PNGs.

## Comparison history and findings

Iteration 1: `runtime-menu/iteration1/comparison-full.png` was opened as one comparison input.

- [P1, fixed] Rename LineEdit expanded below the page and hid Cancel/Save. Fixed the page layout height, fixed the edit/action heights and used start alignment. Post-fix `rename-visible.png` and the focused comparison show the text and both actions simultaneously.
- [P2, fixed] At 288×570 the second view row and About were off the initial viewport even where more work-area height was available. Desired height now 660 DIP, work-clamped; the complete menu is visible at this screen's actual 648 DIP limit. Short screens retain a ScrollView and a fixed header/Done action.
- [P2, fixed] Inner layout was sized against an unintended parent and approached the outer edge. It now explicitly uses the ScrollView's visible width. The final full comparison shows consistent left/right insets and an unobscured outline.

Iteration 2: final Release comparison inputs above were opened after capture. No actionable P0/P1/P2 findings remain within the stated menu-rendering scope. Scrolling intentionally clips partially visible preceding content in the short viewport; the fixed heading/Done and bottom actions remain readable.

## Required fidelity surfaces

- Fonts/typography: Segoe UI with installed CJK fallback; 13 DIP semibold heading, 12 DIP actions, 11 DIP group headings and 10 DIP supporting copy. Chinese text is legible, rename text is visible, names elide instead of crossing controls. Menu density is intentionally smaller than the box title. Text rendering matches the box's renderer, not a raster placeholder.
- Spacing/layout: 14 DIP panel radius and one-physical-pixel outline shared with the box; 12/16 DIP insets, 32 DIP actions, small separators and grouped options. Rename and About actions do not overlap; all six views are present. Smaller menus scroll without resizing the owner.
- Colors/tokens: dark neutral surface, pale foreground, restrained blue selection and numeric accent. Solid, acrylic and glass have distinct fixed tint recipes; blur changes do not change these recipes. Fluent Slider/Switch/LineEdit replace the old light default buttons. Disabled blur is dimmed and accompanied by a reason.
- Image/asset fidelity: existing box SVG assets retained, no generated substitutes. Menu controls are functional code-native controls. Official AboutSlint widget/logo retained, not redrawn. Transparent rounded corner pixel verified in each own-renderer capture.
- Copy/content: original management, theme, snap/follow and six view commands retained. “模糊程度”, numeric 0–96 range, “弱/强”, “恢复 24”, solid-mode explanation and experimental About notice have standalone meaning.

## Interaction checks and limits

Release own-callback suite passed: independent tool window / no taskbar flag, work-area bounds, real GPU properties 0/24/96, unchanged host identities during slider updates, visible rename, fold/no menu clipping, short viewport, About, re-open binding, backdrop removal on close/solid, stopped blur/animation timers. OpenGL and optional D3D configurations passed strict Clippy; 8 frontend and 56 Native tests passed.

Actual mouse hit testing, keyboard traversal/Escape with a focused native control, Chinese IME, outside-click dismissal, mixed DPI, desktop owner/Win+D, device loss, real backdrop appearance and streaming are still manual/device regression items. Escape scope was placed around all menu controls so input focus can bubble to it; this is code integration, not proof of an injected-key test. No such input or desktop capture was performed.

The explicit `--menu-test` mode suppresses automatic focus-loss dismissal so a callback/GPU/renderer test can run while another program is foreground. Manual close callbacks are still tested, but this mode intentionally cannot prove outside-click behavior. Normal runs retain focus-loss dismissal. A first idle sample was rejected when the test menu closed during a focus change; it was not counted as a performance result.

Final artifact SHA256 `51AD8F2B4347EE8B8266A5D3642EC55DC8F6161D902EFB37003105D383C02BBF` was re-tested. Short 12.056 s idle samples: solid working/private memory 93.08/160.75 MiB, CPU delta below counter resolution, handles 643→643; blur 24 after menu use working/private 124.70/211.24 MiB, CPU delta 0.015625 s, handles 934→934. These are process counters, not GPU/DWM/streaming measurements or proof of lowest possible resource use.

## Follow-up polish

- [P3] Wider-name / high-text-scale localization checks and system accent customization can be added when the persistent settings layer is migrated.
- Keep the GPU bridge experimental until desktop layering, multi-screen and GPU/streaming measurements pass.

## Implementation checklist

- [x] Dark grouped menu and consistent panel edges.
- [x] Real blur slider, reset, disabled/failure explanations.
- [x] Input/actions visible; About and complete views accessible.
- [x] Final renderer evidence compared to the references.
- [ ] Full native desktop visual and input validation (outside this renderer-only result).

final result: passed
