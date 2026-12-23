// Finds in the code of a plugin what it imports, and the names in it that lead nowhere. Deno runs this as it reads each
// file. `code.js` knows what there is to say of it.

import { THERE } from "../there.js";

/** Those parts of TypeScript that have something in them that runs. All others only say what type something has. */
const RUNS = new Set([
    "TSAsExpression",
    "TSExportAssignment",
    "TSInstantiationExpression",
    "TSNonNullExpression",
    "TSSatisfiesExpression",
    "TSTypeAssertion",
]);

/** Parts of the code whose names are for something in themselves, or in another file. */
const LABELS = new Set(["BreakStatement", "ContinueStatement", "ImportAttribute", "LabeledStatement", "MetaProperty"]);

const NAMES = /[\p{ID_Start}$_][\p{ID_Continue}$]*/gu;

/** All names in the text of a pattern such as `[first, , third]`, if there is a gap in it. */
const namesAfterGap = (text) => (/[[,]\s*,/.test(text) ? (text.match(NAMES) ?? []) : []);

/** Whether the name at `node` stands for something that the code has from elsewhere in the file, or from nowhere. */
function isUsed(node) {
    const { parent } = node;
    const { type } = parent;
    if ((type.startsWith("TS") && !RUNS.has(type)) || LABELS.has(type)) return false;
    if (type === "ExportSpecifier") return parent.local === node && !parent.parent.source;
    if (type.startsWith("Import") && type.endsWith("Specifier")) return false;
    // `typeof process` is how code asks whether it is there.
    if (type === "UnaryExpression" && parent.operator === "typeof") return false;
    const isKey = parent.key === node && parent.value !== node;
    return parent.computed || !(isKey || parent.property === node);
}

export default {
    name: "glint",
    rules: {
        finds: {
            create(context) {
                /** The names that the file gives to something, and the others that are used in it. */
                const own = new Set(["arguments"]);
                const used = [];
                const says = (node, what, name) => context.report({ node, message: JSON.stringify({ what, name }) });
                const names = (pattern) => {
                    switch (pattern?.type) {
                        case "Identifier":
                            return own.add(pattern.name);
                        case "ObjectPattern":
                            return pattern.properties.forEach((property) => names(property.value ?? property));
                        case "ArrayPattern":
                            pattern.elements.forEach(names);
                            // Deno tells nothing of what comes after a gap: [first, , third].
                            for (const name of namesAfterGap(context.sourceCode.getText(pattern))) own.add(name);
                            return;
                        case "AssignmentPattern":
                            return names(pattern.left);
                        case "RestElement":
                            return names(pattern.argument);
                        case "TSParameterProperty":
                            return names(pattern.parameter);
                    }
                };
                const isNamed = ({ id, params }) => [id, ...(params ?? [])].forEach(names);
                const isImported = ({ local }) => names(local);
                const comesFrom = ({ source }) => source && says(source, "import", source.value);
                const builds = ({ callee }) => {
                    if (callee.name === "Function") says(callee, "builds", callee.name);
                };
                return {
                    ImportDeclaration: comesFrom,
                    ExportNamedDeclaration: comesFrom,
                    ExportAllDeclaration: comesFrom,
                    ImportExpression({ source }) {
                        if (typeof source.value === "string") comesFrom({ source });
                        else says(source, "unnamed");
                    },
                    TSImportEqualsDeclaration(node) {
                        names(node.id);
                        says(node, "equals");
                    },
                    CallExpression: builds,
                    NewExpression: builds,
                    ArrowFunctionExpression: isNamed,
                    ClassDeclaration: isNamed,
                    ClassExpression: isNamed,
                    FunctionDeclaration: isNamed,
                    FunctionExpression: isNamed,
                    TSDeclareFunction: isNamed,
                    TSEnumDeclaration: isNamed,
                    TSModuleDeclaration: isNamed,
                    VariableDeclarator: isNamed,
                    CatchClause: ({ param }) => names(param),
                    ImportSpecifier: isImported,
                    ImportDefaultSpecifier: isImported,
                    ImportNamespaceSpecifier: isImported,
                    Identifier(node) {
                        if (isUsed(node)) used.push(node);
                    },
                    "Program:exit"() {
                        for (const node of used) {
                            if (own.has(node.name)) continue;
                            if (node.name === "eval") says(node, "builds", node.name);
                            else if (!THERE.has(node.name)) says(node, "foreign", node.name);
                        }
                    },
                };
            },
        },
    },
};
