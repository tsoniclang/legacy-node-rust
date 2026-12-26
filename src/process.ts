declare function programArguments(): string[];
import { workingFolder } from "./system/context";
declare function endProgram(code: int32): never;
declare function writeStream(error: boolean, text: string): void;

export function argv(): string[] { return programArguments(); }
export function cwd(): string { return workingFolder(); }
export function exit(code: int32): never { endProgram(code); }

export class WriteStream {
    private readonly error: boolean;
    constructor(error: boolean) { this.error = error; }
    write(text: string): void { writeStream(this.error, text); }
}

export function stderr(): WriteStream { return new WriteStream(true); }
export function stdout(): WriteStream { return new WriteStream(false); }
