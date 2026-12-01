import path from "node:path";

const textMatchers = new Set([
  "includes",
  "startsWith",
  "endsWith",
  "match",
  "search",
]);
const errorNames = /^(e|err|error|message)$/;

function holdsErrorText(node) {
  if (!node) return false;
  if (node.type === "Identifier") return errorNames.test(node.name);
  if (node.type === "MemberExpression")
    return (
      node.property.type === "Identifier" &&
      /^(error|message)$/.test(node.property.name)
    );
  if (node.type === "LogicalExpression") return holdsErrorText(node.left);
  if (node.type === "ChainExpression") return holdsErrorText(node.expression);
  return (
    node.type === "CallExpression" &&
    node.callee.type === "Identifier" &&
    node.callee.name === "String" &&
    holdsErrorText(node.arguments[0])
  );
}

const noErrorTextMatch = {
  meta: {
    type: "problem",
    schema: [],
    messages: {
      match:
        "Classify this error where it is produced, or in a classifier such as sync-issues.ts. Matching its wording here breaks when the message changes.",
    },
  },
  create(context) {
    return {
      CallExpression(node) {
        const callee = node.callee;
        if (
          callee.type !== "MemberExpression" ||
          callee.property.type !== "Identifier"
        )
          return;
        const name = callee.property.name;
        const tested =
          name === "test" && "regex" in callee.object
            ? node.arguments[0]
            : textMatchers.has(name)
              ? callee.object
              : undefined;
        if (holdsErrorText(tested))
          context.report({ node, messageId: "match" });
      },
    };
  },
};

const noDirectWebLink = {
  meta: {
    type: "problem",
    schema: [],
    messages: {
      open: "The WebView cannot open a browser window. Hand the URL to the native side with open_web_link.",
      target:
        "A link that leaves Orka needs a native handoff and a failure message. Reuse an existing link component.",
    },
  },
  create(context) {
    return {
      "CallExpression[callee.object.name='window'][callee.property.name='open']"(
        node,
      ) {
        context.report({ node, messageId: "open" });
      },
      "JSXAttribute[name.name='target']"(node) {
        context.report({ node, messageId: "target" });
      },
    };
  },
};

const overlayPrimitive =
  /^@radix-ui\/react-(popover|dropdown-menu|context-menu|select)$/;

const noNewOverlayPrimitive = {
  meta: {
    type: "problem",
    schema: [],
    messages: {
      primitive:
        "Reuse an existing menu, popover or select. A new one has to hold while busy, bind to the item clicked and return focus when dismissed.",
    },
  },
  create(context) {
    return {
      ImportDeclaration(node) {
        if (overlayPrimitive.test(node.source.value))
          context.report({ node, messageId: "primitive" });
      },
    };
  },
};

const colorLiteral =
  /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$|\b(?:rgb|hsl)a?\(/i;

const noColorLiteral = {
  meta: {
    type: "problem",
    schema: [],
    messages: {
      color:
        "Use a design-system token. A literal color misses every consumer when the token changes.",
    },
  },
  create(context) {
    const check = (node, text) => {
      if (colorLiteral.test(text)) context.report({ node, messageId: "color" });
    };
    return {
      Literal(node) {
        if (typeof node.value === "string") check(node, node.value);
      },
      TemplateElement(node) {
        check(node, node.value.cooked ?? "");
      },
    };
  },
};

const rendererEntryFiles = ["app.tsx", "main.tsx", "onboarding-preview.ts"];
const rendererEntryModules = new Set(
  rendererEntryFiles.map((file) => path.posix.parse(file).name),
);

function rendererPath(file) {
  const root = "/apps/mac/src/";
  const filename = file.split(path.sep).join("/");
  const start = filename.lastIndexOf(root);
  return start === -1 ? undefined : filename.slice(start + root.length);
}

function area(file) {
  const [folder, feature, ...rest] = file.split("/");
  if (folder === "components") {
    if (!feature || ["app", "root", "hooks", "lib"].includes(feature))
      return undefined;
    if (rest.length || !path.posix.extname(feature)) return feature;
    return undefined;
  }
  if (feature)
    return folder === "hooks" || folder === "lib" ? folder : undefined;
  return "root";
}

const allowlist = {
  type: "object",
  additionalProperties: { type: "array", items: { type: "string" } },
};

const featureBoundaries = {
  meta: {
    type: "problem",
    schema: [allowlist, allowlist, allowlist],
    messages: {
      boundary:
        "{{from}} may not import from {{to}}. Move the shared piece down into ui, platform or lib, or add the dependency to featureDependencies in eslint.config.js with a reason.",
      unconfigured:
        "{{file}} must live in a renderer folder listed in featureDependencies in eslint.config.js.",
    },
  },
  create(context) {
    const file = rendererPath(context.filename);
    if (!file) return {};
    const [dependencies = {}, exceptions = {}, typeExceptions = {}] =
      context.options;
    const from = rendererEntryFiles.includes(file) ? "app" : area(file);
    if (!from || !Object.hasOwn(dependencies, from)) {
      return {
        Program(node) {
          context.report({ node, messageId: "unconfigured", data: { file } });
        },
      };
    }
    const allowed = dependencies[from];
    const check = (node, source) => {
      const specifier =
        source?.type === "TemplateLiteral" && source.expressions.length === 0
          ? source.quasis[0].value.cooked
          : source?.value;
      if (typeof specifier !== "string" || !specifier.startsWith(".")) return;
      const target = rendererPath(
        path.resolve(
          path.dirname(context.filename),
          specifier.split(/[?#]/, 1)[0],
        ),
      );
      if (!target || exceptions[file]?.includes(target)) return;
      const typeOnly =
        node.type === "TSImportType" ||
        node.importKind === "type" ||
        node.exportKind === "type";
      if (typeOnly && typeExceptions[file]?.includes(target)) return;
      const modulePath = path.posix.parse(target);
      const to =
        !modulePath.dir && rendererEntryModules.has(modulePath.name)
          ? "app"
          : area(target);
      if (to === from || allowed.includes(to)) return;
      context.report({
        node,
        messageId: "boundary",
        data: { from, to: to ?? target },
      });
    };
    return {
      ImportDeclaration: (node) => check(node, node.source),
      ExportNamedDeclaration: (node) => check(node, node.source),
      ExportAllDeclaration: (node) => check(node, node.source),
      ImportExpression: (node) => check(node, node.source),
      TSImportType: (node) => check(node, node.source),
    };
  },
};

const baselineGaps = {
  globals: {
    structuredClone: "a typed copy, such as spreading each nested object",
  },
  statics: {
    "Object.hasOwn": "Object.prototype.hasOwnProperty.call",
    "Object.groupBy": "a loop into a Map or object",
    "Map.groupBy": "a loop into a Map",
    "Promise.withResolvers": "new Promise",
    "Array.fromAsync": "a for await loop",
    "crypto.randomUUID": "createRequestId from lib/request-id",
  },
  methods: {
    at: "list[list.length - 1], or .pop() on a list made for the purpose",
    findLast: "a reverse loop",
    findLastIndex: "a reverse loop",
    toSorted: "[...list].sort()",
    toReversed: "[...list].reverse()",
    toSpliced: "a copy and splice",
  },
};

const browserGlobals = new Set(["globalThis", "window", "self"]);

function memberName(node) {
  if (!node.computed && node.property.type === "Identifier")
    return node.property.name;
  if (
    node.property.type === "Literal" &&
    typeof node.property.value === "string"
  )
    return node.property.value;
}

const webkitBaseline = {
  meta: {
    type: "problem",
    schema: [],
    messages: {
      missing:
        "{{name}} is missing from the WebKit in macOS 12.0, the minimum in tauri.conf.json, and fails there at runtime. Use {{instead}} instead.",
    },
  },
  create(context) {
    const isGlobal = (node) => context.sourceCode.isGlobalReference(node);
    const globalName = (node) => {
      if (isGlobal(node)) return node.name;
      if (
        node.type === "MemberExpression" &&
        browserGlobals.has(node.object.name) &&
        isGlobal(node.object)
      )
        return memberName(node);
    };
    const report = (node, key, gaps, name = key) => {
      if (Object.hasOwn(gaps, key))
        context.report({
          node,
          messageId: "missing",
          data: { name, instead: gaps[key] },
        });
    };
    return {
      CallExpression(node) {
        const callee = node.callee;
        if (callee.type === "Identifier" && isGlobal(callee))
          report(node, callee.name, baselineGaps.globals);
      },
      MemberExpression(node) {
        const property = memberName(node);
        if (!property) return;
        const { parent } = node;
        if (parent.type === "UnaryExpression" && parent.operator === "typeof")
          return;
        const owner = globalName(node.object);
        if (browserGlobals.has(owner))
          report(node, property, baselineGaps.globals);
        if (owner) report(node, `${owner}.${property}`, baselineGaps.statics);
        if (parent.type === "CallExpression" && parent.callee === node)
          report(parent, property, baselineGaps.methods, `.${property}()`);
      },
    };
  },
};

export default {
  rules: {
    "no-error-text-match": noErrorTextMatch,
    "no-direct-web-link": noDirectWebLink,
    "no-new-overlay-primitive": noNewOverlayPrimitive,
    "no-color-literal": noColorLiteral,
    "feature-boundaries": featureBoundaries,
    "webkit-baseline": webkitBaseline,
  },
};
