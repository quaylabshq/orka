# @thencee/ui

Thencee's design system: tokens and component stylesheets in plain CSS. It imports nothing from `apps/mac` and needs no Tailwind, so any React or Next.js app can use it.

## Commands

Run these from the repository root.

- `bun run gallery` regenerates the tokens and opens the gallery at `http://127.0.0.1:5180/`. It opens on direction D. Add `?direction=a|b|c|d|e&theme=light|dark` to pin a direction and a theme.
- `bun packages/thencee-ui/scripts/build-tokens.ts` writes `src/tokens.css` from `src/registry.ts` and prints contrast pairs below WCAG AA. Add `--check` to fail when `tokens.css` is stale.

## Tokens

`src/registry.ts` is the only source. Never edit `src/tokens.css` by hand.

- Tier 1 holds raw values. Fixed scales cover type, space, icons, layout, layers, and opacity. Each direction sets twelve-step color scales and a few dials: control height, radius, border contrast, focus ring, and motion.
- Borders are gray steps 6 to 8. The border dial scales how far each step sits from the app background, so D and E keep Crisp's greys with quieter hairlines.
- Radius has a scale (`--radius-sm` to `--radius-xl`, plus `--radius-full`) and four roles a direction maps onto it: `--radius-control`, `--radius-item`, `--radius-badge`, and `--radius-segmented`. Component CSS uses only these variables. A shape nested inside another subtracts the gap, as menu items do with `calc(var(--radius-lg) - var(--space-1))`. `--curve-inset` adds inline padding inside rounded controls so labels clear the curve.
- Tier 2 holds semantic tokens such as `--bg-app` and `--fg-muted`. Each one points at a raw step, and the mapping is the same in every direction. The exception is `--border-focus`, which each direction's focus dial picks along with the ring's width and gap.
- Tier 3 holds component tokens such as `--switch-thumb`. Add one only when a component cannot use a semantic token.

Set `data-direction` on `<html>`. The theme follows `prefers-color-scheme`. Set `data-theme="light"` or `data-theme="dark"` to override it.

## Fonts

`index.css` imports `fonts.css`, which loads every face from the package's dependencies, so nothing needs installing. All three are under the SIL Open Font License.

- `--font-display` is Inter Display, for titles and headings. It is Inter's variable file from `@fontsource-variable/inter` with the optical size axis set to 32, the same file the app's "Orka Display Inter" uses.
- `--font-body` is Inter Variable.
- `--font-mono` is Geist Mono Variable from `@fontsource-variable/geist-mono`, for identifiers, paths, counts and code, never running prose. Inline `<code>` takes the surrounding size times `--font-mono-scale`, 0.96, so a command reads the same size as the Inter around it.

## Component class names

Import `@thencee/ui/index.css`, or import `@thencee/ui/fonts.css`, `@thencee/ui/tokens.css` and single files from `@thencee/ui/components/`. Each component has one file.

- **Block.** `th-` plus the component name: `.th-button`, `.th-sidebar`.
- **Element.** Two underscores: `.th-button__spinner`, `.th-sidebar__item`.
- **Modifier.** Two hyphens, for a variant or a size that the markup chooses: `.th-button--primary`, `.th-button--sm`.
- **State.** Never a class. Use the native pseudo-class or the attribute that Radix and ARIA already set.

| State          | Selector                                                       |
| -------------- | -------------------------------------------------------------- |
| Hover, pressed | `:hover`, `:active`, and `[data-highlighted]` in menus         |
| Focus          | `:focus-visible`, and `:focus-within` on field wrappers        |
| Disabled       | `:disabled`, `[data-disabled]`, `[aria-disabled=true]`         |
| On, open       | `[data-state=checked]`, `[data-state=on]`, `[data-state=open]` |
| Selected       | `[aria-selected=true]`, `[data-state=selected]`                |
| Current page   | `[aria-current=page]`                                          |
| Error          | `[aria-invalid=true]`                                          |
| Loading        | `[aria-busy=true]`                                             |

The gallery shows every state at once with `data-force="hover"`, `data-force="active"`, or `data-force="focus"`. Use `data-force` only in the gallery.

Variables that start with `--_`, such as `--_bg` in `button.css`, are private to one stylesheet.
