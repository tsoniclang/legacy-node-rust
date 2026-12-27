import { mkdtempSync, writeFileSync, readFileSync, rmSync, RmOptions } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { stdout } from "node:process";

export async function main(): Task<void> {
    const folder = mkdtempSync("rust-files-");
    try {
        const path = join(folder, "text");
        writeFileSync(path, "αβ");
        if (readFileSync(path, "hex") !== "ceb1ceb2") throw new Error("hex");
        const text = await readFile(path, "utf8");
        if (text !== "αβ") throw new Error("readFile");
        stdout().write("ok\n");
    } finally {
        let options = new RmOptions();
        options.recursive = true;
        rmSync(folder, options);
    }
}
