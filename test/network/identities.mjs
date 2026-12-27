import { execFileSync } from "node:child_process";

// https.ts checks the numeric host with SNI disabled and explicitly
// negotiates ECDSA+SHA256 in a separate connection. Keep the two CAs
// distinct so the strict-policy retry still rejects the old identity.
export function identities(folder, https) {
    const openssl = (...args) => execFileSync("openssl", args, { cwd: folder, stdio: "pipe" });
    for (const name of ["old", "new"]) {
        openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
            "-nodes", "-days", "1", "-subj", "/CN=localhost",
            "-addext", "subjectAltName=DNS:localhost,IP:127.0.0.1",
            "-keyout", name + ".key", "-out", name + ".crt");
    }
    if (https) openssl("pkcs12", "-export", "-in", "new.crt", "-inkey", "new.key",
        "-passout", "pass:", "-out", "new.pfx");
}
