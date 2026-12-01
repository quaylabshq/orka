# The design gate

An interface change earns trust by passing checks, not by waiting for one person to look at it. The design owner's attention is kept for decisions that change what Orka is.

## Tiers

Decide the tier before designing. When two apply, the higher letter wins.

| Tier | The change                                                                                                                                                                                                     | What happens                                                                                                                                                 |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| A    | Uses only existing tokens and components, and every check below passes                                                                                                                                         | Ready for review. No design sign-off needed                                                                                                                  |
| B    | Passes the checks and adds a screen, dialog or state from existing components, or rewords a primary action, status or error                                                                                    | Stays a draft with a short design note and before and after captures until the design owner reviews it. This wait is temporary and the design owner lifts it |
| C    | Adds or changes a token, adds a shared component or interaction pattern, changes a shared control's default look, touches onboarding or sign-in, adds copper or any color in a new place, or raises a baseline | The design owner decides. Bring one recommendation, with alternatives built and captured when the choice is about appearance                                 |

State the tier and the reason in the pull request.

## The checks

These run in CI with every other test.

| Check          | Command                                             | Fails when                                                                                                                                                                                                                                                                                             |
| -------------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Lint           | `npm run lint`                                      | A file breaks a renderer rule, such as importing a dialog or menu primitive directly                                                                                                                                                                                                                   |
| Literal values | `npm test` (`tests/design-literals.test.ts`)        | A style file has more literal colors, radii, font sizes, font families, shadows, timings, glass or `!important` than its baseline. Gradients are allowed; a literal color inside one still counts                                                                                                      |
| Rendered audit | `npm run test:ui` (`tests/ui/design-audit.spec.ts`) | Home, Memories, Skills, Settings or the sync menu, at 1160x800 or 900x640, renders a color, font size, font, radius or shadow that is not a token, a gradient with a color that is not a token, or glass; gains a target under 24px; or scrolls horizontally                                           |
| State gate     | `npm run test:ui` (`tests/ui/state-gate.spec.ts`)   | A listed state stops opening, renders a value outside the design system, or loses a behavior it had: a dialog that no longer fits the window, keeps focus, closes on Escape or returns focus; an empty or error state that says nothing; an error with no way out; navigation that locks while loading |

The rendered audit reads every custom property the page defines and treats their resolved values as the allowed set. It then checks each visible element's computed style against that set.

Both baselines record what already existed. They do not need to be clean, and a change does not have to fix what is already there. A check fails only on what a change adds.

## The state list

Regressions hide in the states nobody opens by hand: a dialog at the smallest window, an empty list, a failed load. `tests/ui/state-gate.spec.ts` holds a list of such states. Each entry says what kind of state it is (dialog, empty, error or loading), how to reach it with the existing fixtures, and for a dialog what opened it. CI opens every one at both window sizes.

It starts with dialogs and confirmations and with empty, loading and error states. When you add or change a dialog or one of those states, add it to the list in the same change. A feature whose states are not listed is not protected.

## Updating a baseline

Lowering a baseline is always welcome: after removing literals or fixing a small target, record it so the gain is kept.

```sh
ORKA_DESIGN_BASELINE=write npx tsx --test tests/design-literals.test.ts
ORKA_DESIGN_BASELINE=write npx playwright test tests/ui/design-audit.spec.ts tests/ui/state-gate.spec.ts --workers=1
```

Raising a baseline means the product now has a value outside the design system. That is a Tier C change. Say why in the pull request.

## What the checks cannot see

They measure. They do not judge hierarchy, alignment, wording, or whether a screen feels like Orka. Review against [the style guide](style-guide.md) covers that. They also run in a browser with a simulated native side, so window chrome, the menu-bar panel and anything the real macOS app draws are not covered.

When review still has to correct the design of a change that passed, close the gap at the highest level that works: a token, a lint rule, an audit check, a spec, and only last a sentence in the guide.
