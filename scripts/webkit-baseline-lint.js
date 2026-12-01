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

export default { rules: { "webkit-baseline": webkitBaseline } };
