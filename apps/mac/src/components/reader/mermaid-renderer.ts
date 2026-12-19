import type { Mermaid } from "mermaid";

let runtime: Promise<Mermaid> | undefined;
let pending: Promise<unknown> = Promise.resolve();
let nextId = 0;
const MAX_SOURCE_LENGTH = 50_000;

function loadMermaid() {
  runtime ??= import("mermaid")
    .then(({ default: mermaid }) => {
      const probe = document.createElement("span");
      document.body.append(probe);
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = 1;
      const pixel = canvas.getContext("2d", { willReadFrequently: true })!;
      const token = (name: string) => {
        probe.style.color = `var(${name})`;
        pixel.clearRect(0, 0, 1, 1);
        pixel.fillStyle = getComputedStyle(probe).color;
        pixel.fillRect(0, 0, 1, 1);
        const channels = pixel.getImageData(0, 0, 1, 1).data;
        return `#${[...channels].map((value) => value.toString(16).padStart(2, "0")).join("")}`;
      };
      const themeVariables = {
        background: token("--surface-secondary"),
        primaryColor: token("--surface-tertiary"),
        primaryTextColor: token("--text-primary"),
        primaryBorderColor: token("--border-subtle"),
        secondaryColor: token("--surface-secondary"),
        tertiaryColor: token("--surface-tertiary"),
        lineColor: token("--text-secondary"),
        textColor: token("--text-primary"),
      };
      probe.remove();
      mermaid.initialize({
        startOnLoad: false,
        securityLevel: "strict",
        suppressErrorRendering: true,
        maxTextSize: MAX_SOURCE_LENGTH,
        maxEdges: 500,
        htmlLabels: false,
        flowchart: { htmlLabels: false },
        theme: "base",
        look: "classic",
        fontFamily: getComputedStyle(document.body).fontFamily,
        themeVariables: {
          darkMode: true,
          dropShadow: "none",
          ...themeVariables,
        },
        secure: [
          "secure",
          "securityLevel",
          "startOnLoad",
          "suppressErrorRendering",
          "maxTextSize",
          "maxEdges",
          "htmlLabels",
          "flowchart",
          "theme",
          "themeVariables",
          "themeCSS",
          "fontFamily",
          "look",
        ],
      });
      return mermaid;
    })
    .catch((error: unknown) => {
      runtime = undefined;
      throw error;
    });
  return runtime;
}

export function renderMermaid(source: string): Promise<string> {
  if (source.length > MAX_SOURCE_LENGTH)
    return Promise.reject(new Error("Diagram is too large"));
  const result = pending.then(async () => {
    const mermaid = await loadMermaid();
    const container = document.createElement("div");
    container.className = "mermaid-measure";
    container.setAttribute("aria-hidden", "true");
    document.body.append(container);
    try {
      const { svg } = await mermaid.render(
        `orka-diagram-${++nextId}`,
        source,
        container,
      );
      const parsedSvg = new DOMParser().parseFromString(svg, "image/svg+xml");
      if (parsedSvg.querySelector("parsererror"))
        throw new Error("Invalid diagram SVG");
      parsedSvg.querySelectorAll("a").forEach((link) => {
        link.replaceWith(...Array.from(link.childNodes));
      });
      parsedSvg
        .querySelectorAll("script, foreignObject, image")
        .forEach((node) => node.remove());
      parsedSvg.querySelectorAll("*").forEach((node) => {
        node.classList.remove("clickable");
        for (const attribute of Array.from(node.attributes)) {
          if (/^on/i.test(attribute.name) || attribute.name === "tabindex")
            node.removeAttribute(attribute.name);
        }
      });
      const root = parsedSvg.documentElement;
      if (
        root instanceof SVGSVGElement &&
        root.getAttribute("width") === "100%"
      ) {
        const width = root.viewBox.baseVal.width;
        if (Number.isFinite(width) && width > 0) {
          root.setAttribute("width", String(width));
        }
      }
      return new XMLSerializer().serializeToString(root);
    } finally {
      container.remove();
    }
  });
  pending = result.catch(() => {});
  return result;
}
