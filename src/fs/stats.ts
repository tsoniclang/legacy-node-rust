export class Stats {
    readonly size: int64;
    readonly mtimeMs: float64;
    private readonly file: boolean;
    private readonly folder: boolean;
    private readonly link: boolean;

    constructor(size: int64, mtimeMs: float64, file: boolean, folder: boolean, link: boolean) {
        this.size = size;
        this.mtimeMs = mtimeMs;
        this.file = file;
        this.folder = folder;
        this.link = link;
    }

    isFile(): boolean { return this.file; }
    isDirectory(): boolean { return this.folder; }
    isSymbolicLink(): boolean { return this.link; }
}
