const textMatchers = new Set([
  "includes",
  "startsWith",
  "endsWith",
  "match",
  "search",
]);
const errorNames = /^(e|err|error|message)$/;
const textNormalizers = new Set([
  "toLowerCase",
  "toUpperCase",
  "toLocaleLowerCase",
  "toLocaleUpperCase",
  "trim",
  "trimStart",
  "trimEnd",
]);

function staticString(node) {
  if (node?.type === "TemplateLiteral" && node.expressions.length === 0)
    return node.quasis[0].value.cooked;
  return typeof node?.value === "string" ? node.value : undefined;
}

function propertyName(node) {
  if (!node.computed && node.property.type === "Identifier")
    return node.property.name;
  return staticString(node.property);
}

function holdsErrorText(node) {
  if (!node) return false;
  if (node.type === "Identifier") return errorNames.test(node.name);
  if (node.type === "MemberExpression")
    return /^(error|message)$/.test(propertyName(node));
  if (node.type === "LogicalExpression") return holdsErrorText(node.left);
  if (node.type === "ChainExpression") return holdsErrorText(node.expression);
  if (node.type !== "CallExpression") return false;
  if (node.callee.type === "MemberExpression")
    return (
      textNormalizers.has(propertyName(node.callee)) &&
      holdsErrorText(node.callee.object)
    );
  return (
    node.callee.type === "Identifier" &&
    node.callee.name === "String" &&
    holdsErrorText(node.arguments[0])
  );
}

function isRegexLiteral(node) {
  return node?.type === "Literal" && node.regex !== undefined;
}

function constInitializer(node, sourceCode) {
  for (let scope = sourceCode.getScope(node); scope; scope = scope.upper) {
    const variable = scope.set.get(node.name);
    if (!variable) continue;
    const [definition] = variable.defs;
    if (
      variable.defs.length === 1 &&
      definition.type === "Variable" &&
      definition.parent.kind === "const" &&
      definition.node.id.type === "Identifier"
    )
      return definition.node.init;
    return undefined;
  }
  return undefined;
}

function isRegex(node, sourceCode) {
  return (
    isRegexLiteral(node) ||
    (node.type === "Identifier" &&
      isRegexLiteral(constInitializer(node, sourceCode)))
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
        if (callee.type !== "MemberExpression") return;
        const name = propertyName(callee);
        const tested =
          (name === "test" || name === "exec") &&
          isRegex(callee.object, context.sourceCode)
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

function jsxValue(attribute) {
  const value = attribute?.value;
  return value?.type === "JSXExpressionContainer" ? value.expression : value;
}

function constantString(node, sourceCode, active = new Set()) {
  const literal = staticString(node);
  if (literal !== undefined || !node) return literal;
  if (node.type === "Identifier") {
    const initializer = constInitializer(node, sourceCode);
    if (!initializer || active.has(initializer)) return undefined;
    active.add(initializer);
    const result = constantString(initializer, sourceCode, active);
    active.delete(initializer);
    return result;
  }
  if (node.type !== "BinaryExpression" || node.operator !== "+")
    return undefined;
  const left = constantString(node.left, sourceCode, active);
  const right = constantString(node.right, sourceCode, active);
  return left !== undefined && right !== undefined ? left + right : undefined;
}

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
      CallExpression(node) {
        const { callee } = node;
        if (
          callee.type === "MemberExpression" &&
          callee.object.type === "Identifier" &&
          callee.object.name === "window" &&
          propertyName(callee) === "open"
        )
          context.report({ node, messageId: "open" });
      },
      JSXOpeningElement(node) {
        if (node.name.type !== "JSXIdentifier" || node.name.name !== "a")
          return;
        const find = (name) =>
          node.attributes.find(
            (attribute) =>
              attribute.type === "JSXAttribute" && attribute.name.name === name,
          );
        const href = find("href") ?? find("xlinkHref");
        const value = jsxValue(href);
        const prefix =
          value?.type === "TemplateLiteral"
            ? value.quasis[0].value.cooked
            : constantString(value, context.sourceCode);
        const target = find("target");
        if (/^\s*(?:https?:)?\/\//i.test(prefix ?? ""))
          context.report({ node: href, messageId: "target" });
        else if (
          target &&
          constantString(
            jsxValue(target),
            context.sourceCode,
          )?.toLowerCase() !== "_self"
        )
          context.report({ node: target, messageId: "target" });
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
    const check = (node) => {
      if (node.importKind === "type" || node.exportKind === "type") return;
      if (
        node.specifiers?.length &&
        node.specifiers.every(
          (specifier) =>
            specifier.importKind === "type" || specifier.exportKind === "type",
        )
      )
        return;
      if (overlayPrimitive.test(staticString(node.source)))
        context.report({ node, messageId: "primitive" });
    };
    return {
      ImportDeclaration: check,
      ExportNamedDeclaration: check,
      ExportAllDeclaration: check,
      ImportExpression: check,
    };
  },
};

const hex = "#(?:[0-9a-f]{8}|[0-9a-f]{6}|[0-9a-f]{4}|[0-9a-f]{3})";
const standaloneHex = new RegExp("^" + hex + "$", "i");
const embeddedHex = new RegExp("(?:^|[\\s,(])" + hex + "(?=$|[\\s,);])", "i");
const utilityHex = new RegExp("\\[" + hex + "\\]", "i");
const colorFunction = /\b(?:rgb|hsl)a?\(/i;
const cssUrl = /\burl\(\s*(?:"[^"]*"|'[^']*'|[^)]*)\s*\)/gi;
const styleProperty =
  /^(?:style|color|background\w*|border\w*|outline\w*|boxShadow|textShadow|filter|fill|stroke)$/;

function valueName(node) {
  let parent = node.parent;
  while (
    parent?.type === "TemplateLiteral" ||
    parent?.type === "JSXExpressionContainer"
  )
    parent = parent.parent;
  if (parent?.type === "JSXAttribute") return parent.name.name;
  if (parent?.type === "Property" && parent.key !== node)
    return parent.computed
      ? staticString(parent.key)
      : (parent.key.name ?? staticString(parent.key));
  return undefined;
}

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
      const name = valueName(node);
      if (name === "href" || name === "xlinkHref") return;
      const style = styleProperty.test(name);
      const value = style ? text.replace(cssUrl, "") : text;
      if (
        standaloneHex.test(text) ||
        colorFunction.test(value) ||
        utilityHex.test(text) ||
        (style && embeddedHex.test(value))
      )
        context.report({ node, messageId: "color" });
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

export default {
  rules: {
    "no-error-text-match": noErrorTextMatch,
    "no-direct-web-link": noDirectWebLink,
    "no-new-overlay-primitive": noNewOverlayPrimitive,
    "no-color-literal": noColorLiteral,
  },
};
