export class MakeDirectoryOptions {
    recursive: boolean | null;

    constructor() { this.recursive = null; }
}

export class RmOptions {
    force: boolean | null;
    recursive: boolean | null;

    constructor() {
        this.force = null;
        this.recursive = null;
    }
}
