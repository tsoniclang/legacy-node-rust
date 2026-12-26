import { MakeDirectoryOptions, RmOptions } from "./fs/options";
import { Stats } from "./fs/stats";
export { MakeDirectoryOptions, RmOptions } from "./fs/options";
export { Stats } from "./fs/stats";

declare function statNumbers(path: string, follow: boolean): int64[4];
declare function pathExists(path: string): boolean;
declare function readBytes(path: string): uint8[];
declare function readText(path: string, encoding: string): string;
declare function writeBytes(path: string, data: Slice<uint8>, append: boolean): void;
declare function writeText(path: string, data: string, append: boolean): void;
declare function copyContents(source: string, target: string): void;
declare function makeFolder(path: string, parents: boolean): string | null;
declare function listFolder(path: string): string[];
declare function fullPath(path: string): string;
declare function renameEntry(source: string, target: string): void;
declare function makeLink(target: string, path: string): void;
declare function removeEntry(path: string, force: boolean, recursive: boolean): void;

function toStats(found: int64[4]): Stats {
    const size = found[1];
    // The kind of the entry, the bits of `S_IFMT`.
    const kind = found[0] & 61440;
    const mtimeMs = float64(found[2]) * 1000.0 + float64(found[3]) / 1000000.0;
    return new Stats(size, mtimeMs, kind === 32768, kind === 16384, kind === 40960);
}

function fileEncoding(name: string): string {
    const key = name.lower();
    if (key === "utf8" || key === "utf-8") return "utf8";
    throw new Error("ERR_INVALID_ARG_VALUE: Unsupported file encoding " + name);
}

export function copyFileSync(from: string, to: string): void { copyContents(from, to); }

export function existsSync(path: string): boolean { return pathExists(path); }

export function lstatSync(path: string): Stats { return toStats(statNumbers(path, false)); }

export function mkdirSync(path: string): void { makeFolder(path, false); }

export function mkdirSync(path: string, options: MakeDirectoryOptions): string | null {
    return makeFolder(path, options.recursive ?? false);
}


export function readFileSync(path: string): uint8[] { return readBytes(path); }

export function readFileSync(path: string, encoding: string): string {
    return readText(path, fileEncoding(encoding));
}

export function readdirSync(path: string): string[] { return listFolder(path); }

export function realpathSync(path: string): string { return fullPath(path); }

export function renameSync(from: string, to: string): void { renameEntry(from, to); }

export function rmSync(path: string): void { removeEntry(path, false, false); }

export function rmSync(path: string, options: RmOptions): void {
    removeEntry(path, options.force ?? false, options.recursive ?? false);
}

export function statSync(path: string): Stats { return toStats(statNumbers(path, true)); }

export function symlinkSync(target: string, path: string): void { makeLink(target, path); }


export function writeFileSync(path: string, data: string): void { writeText(path, data, false); }

export function writeFileSync(path: string, data: Slice<uint8>): void { writeBytes(path, data, false); }
