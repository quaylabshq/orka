import { useState } from "react";
import {
  componentTokens,
  foundations,
  grayAlpha,
  isThemed,
  isTint,
  stepVar,
  radiusRoles,
  radiusValue,
  scaleNames,
  scales,
  semanticTokens,
  stepRoles,
  steps,
  type Ref,
  type Theme,
  type TokenValue,
} from "../src/registry.js";

const refLabel = ([scale, step]: Ref) => `${scale} ${step}`;
const valueLabel = (value: TokenValue) =>
  value === "transparent"
    ? "transparent"
    : isTint(value)
      ? `gray 12 at ${Math.round(value.tint.light * 100)}% light, white at ${Math.round(value.tint.dark * 100)}% dark`
      : isThemed(value)
        ? `${refLabel(value.light)} light, ${refLabel(value.dark)} dark`
        : refLabel(value);

const monoWeights = [
  [400, "regular"],
  [500, "medium"],
  [700, "bold"],
] as const;
const monoSamples = [
  "0123456789 O0 Il1 {}[]()<>=!?;:.,'\"`~@#$%&*+-/\\|_^",
  "~/Projects/thencee-desktop/apps/mac/src/main.tsx",
  "session ses_01JF7Q2M8XK4V9C3TZ6B5NHE0R",
  "const synced = await queue.drain({ retries: 3 });",
] as const;

function Scales({ theme }: { theme: Theme }) {
  return (
    <div className="g-scales">
      <div className="g-scales__row">
        <span />
        {stepRoles.map(({ steps: roleSteps, role }) => (
          <span
            key={role}
            className="g-scales__role"
            style={{ gridColumn: `span ${roleSteps.length}` }}
          >
            {role}
          </span>
        ))}
      </div>
      <div className="g-scales__row">
        <span />
        {steps.map((step) => (
          <span key={step} className="g-scales__step">
            {step}
          </span>
        ))}
      </div>
      {scaleNames.map((name) => (
        <div key={name} className="g-scales__row">
          <span className="g-scales__name">{name}</span>
          {steps.map((step) => (
            <span key={step} className="g-swatch" title={`--${name}-${step}`}>
              <span
                className="g-swatch__color"
                style={{ background: `var(--${name}-${step})` }}
              />
              {scales[theme][name].steps[step - 1]}
            </span>
          ))}
        </div>
      ))}
      <div className="g-scales__row">
        <span className="g-scales__name">gray-a</span>
        {steps.map((step) => (
          <span
            key={step}
            className="g-swatch"
            title={stepVar(["gray-a", step])}
          >
            <span
              className="g-swatch__color"
              style={{ background: `var(${stepVar(["gray-a", step])})` }}
            />
            {grayAlpha[theme][step - 1]}
          </span>
        ))}
      </div>
    </div>
  );
}

function TokenTable({
  tokens,
}: {
  tokens: typeof semanticTokens | typeof componentTokens;
}) {
  return (
    <table className="g-table">
      <thead>
        <tr>
          <th>Token</th>
          <th>Maps to</th>
          <th>More contrast</th>
          <th>Use</th>
        </tr>
      </thead>
      <tbody>
        {Object.entries(tokens).map(([name, token]) => (
          <tr key={name}>
            <td>
              <code className="g-token">
                <span
                  className="g-chip"
                  style={{ background: `var(--${name})` }}
                />
                --{name}
              </code>
            </td>
            <td>{valueLabel(token.ref)}</td>
            <td>{"more" in token ? refLabel(token.more) : ""}</td>
            <td className="g-muted">{token.use}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function MotionDemo() {
  const [moved, setMoved] = useState(false);
  const { motion } = foundations;
  const tracks = [
    ["fast", "out", motion.fast],
    ["base", "out", motion.base],
    ["slow", "out", motion.slow],
    ["base", "in-out", motion.base],
  ] as const;
  return (
    <div className="g-motion">
      <button
        type="button"
        className="th-button th-button--sm"
        onClick={() => setMoved(!moved)}
      >
        <span className="th-button__content">Play</span>
      </button>
      {tracks.map(([duration, ease, ms]) => (
        <div key={`${duration}-${ease}`} className="g-motion__track">
          <span className="g-muted">
            --duration-{duration}, --ease-{ease}, {ms}ms
          </span>
          <span className="g-motion__rail">
            <span
              className="g-motion__dot"
              data-moved={moved}
              style={{
                transitionDuration: `var(--duration-${duration})`,
                transitionTimingFunction: `var(--ease-${ease})`,
              }}
            />
          </span>
        </div>
      ))}
    </div>
  );
}

export function Foundations({ theme }: { theme: Theme }) {
  return (
    <section id="foundations" className="g-section">
      <h2 className="g-section__title">Foundations</h2>

      <h3 className="g-subtitle">Color scales, {theme}</h3>
      <Scales theme={theme} />

      <h3 className="g-subtitle">Semantic tokens</h3>
      <TokenTable tokens={semanticTokens} />

      <h3 className="g-subtitle">Component tokens</h3>
      <TokenTable tokens={componentTokens} />

      <div className="g-columns">
        <div>
          <h3 className="g-subtitle">Type</h3>
          <div className="g-stack">
            {Object.entries(foundations.text).map(
              ([name, [size, line, weight, , role]]) => (
                <div key={name} className="g-type">
                  <span
                    style={{
                      font: `var(--text-${name})`,
                      letterSpacing: `var(--text-${name}-tracking)`,
                    }}
                  >
                    {role === "mono"
                      ? "bun run test:native-smoke"
                      : "Memories follow you to every Mac"}
                  </span>
                  <span className="g-muted">
                    --text-{name}, {size}/{line}, {weight}, {role}
                  </span>
                </div>
              ),
            )}
          </div>
          <h3 className="g-subtitle">Mono, Geist Mono</h3>
          <div className="g-stack">
            {monoWeights.map(([weight, label]) => (
              <div
                key={weight}
                className="g-type g-mono"
                style={{ fontWeight: weight }}
              >
                {monoSamples.map((sample) => (
                  <span key={sample}>{sample}</span>
                ))}
                <span className="g-muted">
                  --font-mono, {label} {weight}
                </span>
              </div>
            ))}
          </div>
        </div>
        <div>
          <h3 className="g-subtitle">Spacing, 4px base</h3>
          <div className="g-stack">
            {Object.entries(foundations.space)
              .sort(([, a], [, b]) => a - b)
              .map(([name, value]) => (
                <div key={name} className="g-bar-row">
                  <code>--space-{name}</code>
                  <span
                    className="g-bar"
                    style={{ width: `var(--space-${name})` }}
                  />
                  <span className="g-muted">{value}px</span>
                </div>
              ))}
          </div>
        </div>
      </div>

      <div className="g-columns">
        <div>
          <h3 className="g-subtitle">Radius</h3>
          <div className="g-row">
            {(["sm", "md", "lg", "xl", "full"] as const).map((name) => (
              <div key={name} className="g-tile">
                <span
                  className="g-radius"
                  style={{ borderRadius: `var(--radius-${name})` }}
                />
                <code>--radius-{name}</code>
                <span className="g-muted">{radiusValue(name)}</span>
              </div>
            ))}
          </div>
          <dl className="g-pairs g-pairs--roles">
            {Object.entries(radiusRoles).map(([role, { step, use }]) => (
              <div key={role} title={use}>
                <dt>
                  <code>--radius-{role}</code>
                </dt>
                <dd>
                  {step === "full" ? "full" : `${step}, ${radiusValue(step)}`}
                </dd>
              </div>
            ))}
          </dl>
        </div>
        <div>
          <h3 className="g-subtitle">Elevation</h3>
          <div className="g-row">
            {(["sm", "md", "lg"] as const).map((name) => (
              <div key={name} className="g-tile">
                <span
                  className="g-elevation"
                  style={{ boxShadow: `var(--shadow-${name})` }}
                />
                <code>--shadow-{name}</code>
                <span className="g-muted">
                  {
                    {
                      sm: "Raised controls",
                      md: "Menus, toasts",
                      lg: "Dialogs",
                    }[name]
                  }
                </span>
              </div>
            ))}
          </div>
        </div>
      </div>

      <div className="g-columns">
        <div>
          <h3 className="g-subtitle">Motion</h3>
          <MotionDemo />
        </div>
        <div>
          <h3 className="g-subtitle">Control heights</h3>
          <div className="g-row g-row--end">
            {(["sm", "md", "lg"] as const).map((size) => (
              <div key={size} className="g-tile">
                <button
                  type="button"
                  className={`th-button th-button--${size}`}
                >
                  <span className="th-button__content">Share</span>
                </button>
                <code>--control-{size}</code>
              </div>
            ))}
            <div className="g-tile">
              <span
                className="g-row-height"
                style={{ height: "var(--row-height)" }}
              />
              <code>--row-height</code>
            </div>
          </div>
          <h3 className="g-subtitle">Layout and layers</h3>
          <dl className="g-pairs">
            {Object.entries(foundations.layout).map(([name, value]) => (
              <div key={name}>
                <dt>
                  <code>--layout-{name}</code>
                </dt>
                <dd>{value}px</dd>
              </div>
            ))}
            {Object.entries(foundations.z).map(([name, value]) => (
              <div key={name}>
                <dt>
                  <code>--z-{name}</code>
                </dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        </div>
      </div>
    </section>
  );
}
