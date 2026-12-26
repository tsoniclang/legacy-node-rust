import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = new URL("../", import.meta.url);
const globals = fileURLToPath(new URL("../globals-rust/", root));
const pin = JSON.parse(readFileSync(new URL("form.json", root)))["globals-rust"];
const source = name => execFileSync("git", ["-C", globals, "show", pin.commit + ":" + name]);
const files = readdirSync(new URL("src/network/", root))
    .filter(name => name.endsWith(".rs")).map(name => "src/network/" + name);
const shared = execFileSync("git", ["-C", globals, "ls-tree", "-r", "--name-only", pin.commit, "src/network"],
    { encoding: "utf8" }).split("\n").filter(name => name.endsWith(".rs"));
assert.deepEqual(files.sort(), shared.sort());
for (const name of files) assert(pin.files.includes(name), name);
for (const name of pin.files) {
    assert(readFileSync(new URL(name, root)).equals(source(name)), name);
}
