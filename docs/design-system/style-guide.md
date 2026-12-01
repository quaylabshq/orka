# Orka style guide

This is the opinionated guide for anything a person sees in the Orka desktop app. It exists so a contributor or an agent can design and ship interface work with confidence, and so a reviewer can say "this is not Orka" with a rule to point at.

Exact values live in `apps/mac/src/design-system.css` and the other files in this folder. When this guide and source disagree, source wins and this guide needs fixing. The website, Docs and Dashboard are separate surfaces with their own guidance and are not covered here.

How a change is checked is in [the design gate](design-gate.md).

## The idea

**Orka is an instrument, not a billboard.** People keep it open all day beside the tools they think in. It should read like a well-made gauge: quiet until something needs you, exact when it speaks, and warm where a hand touches it.

That gives one material palette on both surfaces: **copper and pearl on neutral black**.

- Neutral black is the panel. Three flat surfaces, one hairline. No tint.
- Pearl is what you press. The primary action is a warm off-white, never pure white.
- Copper is the only brand color. It means the product is alive: work in progress on Desktop, the invitation to start on Web.

The two surfaces use the same materials for different jobs.

|                | Desktop app                                    | Website                                  |
| -------------- | ---------------------------------------------- | ---------------------------------------- |
| Job            | Be read all day                                | Be understood in five seconds            |
| Copper         | Rare. Live progress and a few accents          | The primary action and the brand moments |
| Primary action | Pearl                                          | Copper, with pearl as the alternative    |
| Type           | Compact, 14px default                          | Editorial, 16px body and large display   |
| Motion         | Only in response to the person or to real work | May stage a reveal once                  |

## What makes it Orka

Each line is a rule and the common alternative it rejects. If a screen could be mistaken for another developer tool, one of these was broken.

1. **Copper, not blue or purple.** No indigo, violet or blue as a brand or accent color, and no glow. Blue exists only as a status color.
2. **Pearl, not white.** The brightest element on any screen is the primary action in pearl. Pure white is not in the palette.
3. **Untinted grays.** Surfaces are neutral. Warmth comes from copper and pearl, never from brown or blue tinted grays.
4. **Flat fill, not glass.** Surfaces are solid fills separated by tone. No blur, translucency or gradient as decoration on app surfaces. The macOS menu-bar panel is the one native exception.
5. **Tone before lines.** Group by surface tone and spacing. Hairlines appear inside lists and tables and at structural edges, not around every card.
6. **Color means state.** Green, red, amber and blue appear only to report status, each as text on its own 12% surface. They never decorate.
7. **One typeface.** Inter for everything a person reads, including paths, counts and steps. IBM Plex Mono only for code and identifiers.
8. **Soft corners with a scale.** Radius comes from the scale and grows with the size of the thing. Controls are not pills and not squares.
9. **Nothing moves unless something happened.** Motion answers an action or shows real work. No idle loops, no decorative entrances in the app. Reduced motion is always honored.
10. **Say what happened.** Copy is short, plain and specific. A label reports the outcome the system acknowledged, not the one hoped for. No slogans, no exclamation marks, no emoji.

## Non-negotiables on both surfaces

- Use tokens. A literal color, radius, font size, shadow or duration in new code is a defect.
- Reuse the existing component before writing a new one.
- Every interactive element has an accessible name that contains its visible text, a visible keyboard focus state, and a target of at least 24 by 24 pixels.
- Every screen works at its smallest supported size without horizontal scrolling.
- Every state the change can reach is designed: empty, loading, populated, long content, error with a way out, and busy.

## How rules are enforced

Each rule below ends with a tag naming what checks it. Prefer rules with the first three; a rule only a person can check will eventually be broken.

- `[lint]` fails `npm run lint`.
- `[test]` fails `tests/design-literals.test.ts`, which counts literal style values per file against a baseline.
- `[audit]` fails `tests/ui/design-audit.spec.ts`, which measures rendered screens against the tokens.
- `[spec]` is exercised by a Playwright spec in `tests/ui`.
- `[review]` is judged in review, against this guide.

# Desktop

The desktop is the instrument. A person has it open for hours next to their editor. The measure of a screen is how little attention it takes to answer "what changed, and does anything need me?"

## Color

| Role                                     | Token                                                       | Value                                      |
| ---------------------------------------- | ----------------------------------------------------------- | ------------------------------------------ |
| Window behind the canvas                 | `surface-primary`                                           | `#0a0a0a`                                  |
| Canvas, cards, grouped content           | `surface-secondary`                                         | `#121212`                                  |
| Raised or hovered fill, tertiary buttons | `surface-tertiary`                                          | `#1c1c1c`                                  |
| The one hairline                         | `border-default`                                            | `#252525`                                  |
| Text, four steps                         | `text-primary`, `-secondary`, `-tertiary`, `-disabled`      | `#f2f2f2`, `#b5b5b5`, `#999999`, `#626262` |
| Primary action                           | `action-solid`                                              | `#f2eeeb` (pearl)                          |
| Brand                                    | `brand-copper` and its deep and light steps                 | `#c4865a`                                  |
| Status                                   | `green`, `red`, `amber`, `blue`, each `-text` on `-surface` | text on a 12% fill                         |

- Use only these tokens for color. `[test]` `[audit]`
- Three surfaces is the whole depth model. Do not add a fourth tone to separate two things; use spacing or the hairline. `[audit]`
- One primary action per view, in pearl. Everything else is secondary or tertiary. `[review]`
- Copper is rare on the desktop. Today it appears in live sync progress, the Primary Brand button and diff highlights. Adding copper anywhere else is a decision for the design owner. `[review]`
- Status color reports state only: a sync result, a conflict, a failure. Never use it to make a section look lively. `[review]`
- No gradients except the copper sweep that shows sync in progress. `[test]` `[audit]`
- Hover is `state-hover` and pressed is `state-pressed`, white at 6% and 10%. Do not invent a lighter surface for hover. `[audit]`

## Type

Inter Variable for everything. IBM Plex Mono for code and identifiers only. The full scale is in `docs/design-system/typography.md`.

- 14px is the default. 12px for supporting text. 10px only for compact metadata. There is no 9, 11, 13 or 15. `[test]` `[audit]`
- Use a named text style, which sets size, weight, line height and letter spacing together. Do not set those four separately. `[test]`
- Three weights: 400, 500, 600. Headings are 600, labels 500, body 400. `[review]`
- Page titles, navigation and resource titles are `label-sm` (14px medium), not a large heading. The app does not shout its own section names. `[review]`
- Paths, counts and steps stay in Inter. Mono is not a way to look technical. `[audit]`
- Formatted Markdown reads at 16px with a 68 character line. `[review]`

## Shape and depth

| Token            | Value | For                                       |
| ---------------- | ----- | ----------------------------------------- |
| `radius-detail`  | 4px   | Tags, keys, small nested pieces           |
| `radius-control` | 9px   | Inputs, search, selectors, medium buttons |
| `radius-surface` | 12px  | Cards, popovers, the workspace canvas     |
| `radius-list`    | 15px  | The Settings source-folder list           |
| `radius-overlay` | 16px  | Dialogs and large floating panels         |
| `radius-full`    | pill  | Avatars, status dots                      |

- Radius comes from this scale and grows with the size of the object. Buttons are 10, 9 and 8px for large, medium and small. `[test]` `[audit]`
- An icon button is a rounded square, never a circle. `[review]`
- Fields are flat fills with no resting border. Hover changes the fill. Focus shows the muted 1px outline with a 2px offset. `[audit]` for the focus state.
- Shadows come from the four shadow tokens and belong to things that float: the workspace, modals, drawers, tooltips. A card in the page has no shadow. `[test]` `[audit]`

## Layout

- Supported sizes are 1160 by 800 and the 900 by 640 minimum. Every screen is checked at both. `[audit]` `[spec]`
- No horizontal scrolling at either size. `[audit]`
- The sidebar holds navigation, then the update card, quick access, Settings and the project picker at the bottom. Do not move the project picker to the top or add a title strip. `[review]`
- The header is 52px. Reading content is capped at 870px wide. `[review]`
- Controls in a toolbar align to the right edge and keep their place across All, empty and filtered states. `[spec]`
- Long names truncate with an ellipsis and keep the full name available on hover and to assistive technology. `[audit]`

## Components

- `Button` and `IconButton` for every action. Medium (36px) by default, small (32px) in toolbars and lists, large (40px) for a prominent action with room. `[review]`
- An action is identifiable at rest. Do not hide a real action as plain text because it looks quieter. `[review]`
- Dialogs go through `Modal` or `Drawer`. `[lint]` Menus, popovers and selects reuse the existing ones. `[review]`
- Icons are Lucide, drawn in the current text color, 16px in a 20px box for medium and large controls and 14px in 18px for small. Align them optically, not only by their box. `[review]`
- A dialog that changes step keeps its frame, title and action anchors still. Long detail scrolls inside. `[review]`
- The menu-bar panel is the exception to flat fill: native translucent glass, compact, with a direct sync action. `[review]`

## States

Every state a change can reach is part of the design.

- **Loading:** the softly blurred skeleton and fade. Keep the header and navigation usable. Keep confirmed content readable during a refresh. No "Loading..." prose. `[spec]` `[review]`
- **Empty:** say what belongs here and offer the one action that fills it. `[review]`
- **Error:** the cause, the draft or selection kept, and a control that recovers, all visible without scrolling at 900 by 640. `[spec]` `[review]`
- **Busy:** a locked surface holds against Escape, outside clicks, Tab and focus leaving. `[spec]`
- **Hover and press:** no size or position change. `[review]`
- **Focus:** always visible on keyboard focus. `[audit]`

## Motion

- Controls ease in 160ms, press in 100ms, popovers leave in 120ms, with the control curve from the tokens. `[test]`
- Motion answers an action or shows real work. The copper sweep runs only while a sync runs. `[review]`
- Reduced motion is honored everywhere. `[review]`
- A panel that grows with progress may expand smoothly. A dialog may not jump. `[review]`

## Copy

- Short, plain, specific. Name the thing and the outcome: "Queued to share", not "Success!". `[review]`
- A label claims only what the native side acknowledged. Queued, sent for approval and shared are different words for different facts. `[spec]` `[review]`
- No slogans, exclamation marks or emoji. No internal names: profiles, command names and error codes stay out of the interface unless the person needs them to act. `[review]`
- A menu item that opens a dialog ends with an ellipsis: "Share with team…". `[review]`
- Visible text is part of the accessible name. A button that shows "Pending 16" is not named something unrelated. `[audit]`

## Known gaps

These existed when the gate was introduced. They are the baseline, not permission to add more.

- The sync status button's accessible name does not contain its visible text.
- An 8px radius is used by the small button and the sidebar selection highlight but has no token.
- Row title buttons and a few controls are under 24px tall.
- About 36 literal colors remain in component CSS outside `design-system.css`.
