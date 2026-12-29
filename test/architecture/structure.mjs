import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = new URL("../../", import.meta.url);
const bytes = file => readFileSync(new URL(file, root));
const pins = JSON.parse(bytes("form.json"));
const globals = fileURLToPath(new URL("../globals-rust/", root));
const pin = pins["globals-rust"];
for (const [repo, { commit, files }] of Object.entries(pins)) {
    const sibling = fileURLToPath(new URL("../" + repo, root));
    assert.match(commit, /^[0-9a-f]{40}$/);
    for (const path of files) {
        const source = execFileSync("git", ["-C", sibling, "show", commit + ":" + path]);
        assert(bytes(path).equals(source), path);
    }
}

function filesIn(folder) {
    return readdirSync(new URL(folder + "/", root), { withFileTypes: true }).flatMap(entry => {
        const path = folder + "/" + entry.name;
        if (!entry.isDirectory()) return [path];
        return filesIn(path);
    });
}

const section = bytes("docs/design.md").toString().split("### Source and test inventory\n")[1];
assert(section, "Missing LLD §2 source and test inventory");
const rows = section.split("\n## ")[0].matchAll(/^\| `((?:src|test)\/[^`\n]+)` \|/gm);
const expected = [...pins["node-mojo"].files, ...Array.from(rows, row => row[1])];
assert.deepEqual([...filesIn("src"), ...filesIn("test")].sort(), expected.sort());

const files = readdirSync(new URL("src/network/", root))
    .filter(name => name.endsWith(".rs")).map(name => "src/network/" + name);
const shared = execFileSync("git", ["-C", globals, "ls-tree", "-r", "--name-only", pin.commit, "src/network"],
    { encoding: "utf8" }).split("\n").filter(name => name.endsWith(".rs"));
assert.deepEqual(files.sort(), shared.sort());
for (const name of files) assert(pin.files.includes(name), name);

// The providers use rustfmt layout. A multiline function closes at its
// declaration's indentation. Skip single-line bodies and foreign declarations.
function checkFunctions(name, lines) {
    const declaration = /^( *)(?:pub(?:\([^)]*\))? )?(?:unsafe )?(?:extern "C" )?fn (\w+)/;
    for (const [start, line] of lines.entries()) {
        const match = declaration.exec(line);
        if (!match || line.endsWith("}")) continue;
        let body = false;
        for (let end = start; end < lines.length; end++) {
            if (lines[end].includes("{")) body = true;
            if (!body && lines[end].endsWith(";")) break;
            if (lines[end] !== match[1] + "}") continue;
            const count = end - start + 1;
            assert(count <= 60, name + ":" + (start + 1) + " " + match[2] + " has " + count + " lines");
            break;
        }
    }
}

function checkFolder(folder, top = false) {
    const entries = readdirSync(folder, { withFileTypes: true });
    const units = new Set(entries.map(entry => entry.name.replace(/\.(rules\.json|rs|ts)$/, "")));
    for (const entry of entries) {
        const url = new URL(entry.name, folder);
        if (entry.isDirectory()) {
            checkFolder(new URL(entry.name + "/", folder));
        } else if (/\.(ts|rs)$/.test(entry.name)) {
            // Only public entry stems at the package root are exempt.
            if (top && entry.name.endsWith(".ts")) units.delete(entry.name.slice(0, -3));
            const lines = readFileSync(url, "utf8").replace(/\n$/, "").split(/\r?\n/);
            assert(lines.length <= 600, url.pathname + " exceeds 600 lines");
            if (entry.name.endsWith(".rs")) checkFunctions(url.pathname, lines);
        }
    }
    assert(units.size <= 20, folder.pathname + " has " + units.size + " units");
}

checkFolder(new URL("src/", root), true);
checkFolder(new URL("../globals-rust/src/", root), true);
