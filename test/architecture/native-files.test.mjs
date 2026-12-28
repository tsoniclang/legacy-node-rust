import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(import.meta.dirname, "../..");
const compiler = process.env.TSONIC_ROOT ?? join(root, "../tsonic");
const moduleFile = join(compiler, "test/architecture/native-files.mjs");
const { checkNativeFiles } = await import(pathToFileURL(moduleFile).href);

const approved = [];
// Frozen unapproved source. Retire a row with its file. Never add rows here.
const remaining = [
    ["build.rs", 28, "97033742970813218daf9fb8737580ea517882acc053ca3b07585c6583c015a4"],
    ["src/buffer.rs", 155, "311ba53613df602a2df7b338e363641a10105c52d3834ca814fde3bf3ae70476"],
    ["src/child_process/launch.rs", 164, "37af0a3040971e1961c9e965397abacaa841c13a4aafe2f7a71729d097d334b7"],
    ["src/child_process/pump.rs", 119, "d655148ac1b22070f2212b895bb0cc24f2d4a5159091c560ea40f91ce36598b6"],
    ["src/child_process/system.rs", 303, "5b20324056bbd52c3c48019730fc12a8e1a61207fa9c8619551fecdf4c47dbd0"],
    ["src/console/state.rs", 46, "54bc922aa2ab6cab90c8d6630f6a43b299836dc0b59b819b27ef1ac7851675fb"],
    ["src/crypto/hash.rs", 59, "6fa638c1c819d42f99f3b9676ecd6a28bb04501e9b0281ef632b0c7240681627"],
    ["src/crypto/kdf.rs", 83, "7c2aef8864f216667ca349f761a0096f70d09650cd8bcb0f3b8e6729a6bd84c1"],
    ["src/crypto/keys.rs", 264, "690f8f557efbeb06d83b13fcd2ad48ac1e9dc5afef0d113c2f059c64336f9847"],
    ["src/crypto/native.rs", 122, "1bd212e5ecdba1e9a158bce920f5a7d3bec43cdc2e9d2a78a29f6650873135b3"],
    ["src/crypto/state.rs", 78, "e174ff834d02cb19cde06a9ca1c696cfcf1832a00d5f6ccd84e3089c5a3cbee6"],
    ["src/crypto/transform.rs", 146, "ecd1521aa3e59563c1b9757b197857cc6066b31e2831b7075659a4234b5414f0"],
    ["src/dns/native.rs", 445, "00815b649060fc470489b9a2f43e6084b79c988839b20233130f2cb1efc7411e"],
    ["src/events/registry.rs", 262, "87f3af783c71b07c98b952e6221df95c1fd122f4e3635fd10f8bf4be0aa77c8e"],
    ["src/events/signals.rs", 109, "0f1289c892b2e594856b58613b9f4a0e4b337d39d4c5b90b11e939b621266931"],
    ["src/events/transport.rs", 21, "0adf340724575d6f3c7b33cbb778eadd100b9004dcb19e34df89933d10ef5c15"],
    ["src/events/wake.rs", 42, "09c9203f5b0a361c3b8acb5dcd1b047c675a9aa164958ef4ac5376faf9c24d26"],
    ["src/events/warning.rs", 60, "05001f1d0e771e10def220f18863101032e8873139591a3b10c08bced5ec87f0"],
    ["src/fs.rs", 313, "9cc89745f9368ec5b3e093f13721838ad3c92e7ddf66bf9c6eee2fbd8deaacce"],
    ["src/fs/copy.rs", 185, "9b7a42c20e623efec783c9f9a15326875166b09d88d9d3de05ab4e0943e54f28"],
    ["src/fs/handle.rs", 241, "32b7a3ef111a1d315e2ee3c175d1b0f7416db767f87124bd1eb5598c8f5674fa"],
    ["src/fs/inotify.rs", 70, "29438268dbda3adc3e53a177afdf182ea462a129c6b0512671e9a880cda7d12b"],
    ["src/fs/promises.rs", 170, "30369a4d211264c69ba4fed4d48d6b35ea18f222b4dd3769e978c293f5e5fea9"],
    ["src/fs/watch_linux.rs", 189, "6d0d72e2baf9c0ef42abfe6d45debbd2e40762afe68eed36259ffdc0822b62c2"],
    ["src/fs/watch_macos.rs", 338, "4a462ab5a41ae5185614b0c7b74eb0ce396b7b08cd7e67fbf56f069f7acf09ab"],
    ["src/http/clock.rs", 23, "c2bff1a8be61ff730af5cc620c220a263f28aa72d750bdd1b3f1ec1617ce1b2d"],
    ["src/http/pool.rs", 81, "0c15cf1190a2e87decdd0ac628e8432bbec068e71f8fcd271e3962862907a10f"],
    ["src/http2/engine.rs", 347, "74cd8b8faf954aa1c5d1c03aaf7893a72316888273806e65a0f22c547f3f99ac"],
    ["src/http2/frames.rs", 354, "14693d46340303b288f8410b92f900834a151a5bad9921a4a3244374152055a5"],
    ["src/intl/icu.rs", 22, "887924ccfa18f36b5c67c8a0c659ff51fe68892dafefc94ed40f895e29996efc"],
    ["src/native.rs", 62, "0c447553f4c8985ab526ee1bd407a2091070f90a7e18b9c5f1efc823f1e86359"],
    ["src/net/options.rs", 18, "5ff471fcb3be85226a05dff95d8001ab091e14a2304bd859d008799e5b33b340"],
    ["src/network/address.rs", 262, "02d8f30eefb5fbbbcc9633f9331d7d754acc3368eb7bc6f7d5a009b3aa01fdf0"],
    ["src/network/context.rs", 342, "920d87609f39f162551c98edb8f0a34001238910d6cb55567c340a43b4e01ef1"],
    ["src/network/framing.rs", 5, "9126df299eb259f382711a93d169f94aa5cc15fab8ca1ce025d19fd8182773c6"],
    ["src/network/pool.rs", 174, "dee6eec0802bffa6e3fc3606aa9561ff0687102d7003840a62659761d49e1e89"],
    ["src/network/socket.rs", 482, "cc2ee5f1749077221dad567da8813d597773ee194abab9d234e57b256dd7ed05"],
    ["src/network/tls.rs", 473, "c56e7ecfd98118f8a5b2d6898eaf872b5e404552e5a7627a407044378e92ddfc"],
    ["src/os.rs", 350, "ceb066fd343e556c5fc567185b5940af3608ffedf8caed7ae9a110367b72164d"],
    ["src/perf_hooks/samples.rs", 150, "bfb4cca8a91de92763182cc0e05f8c06ddb45ed62ce7c2af7decb61c958fcd94"],
    ["src/performance/clock.rs", 208, "179da372a799728a607a05a3cb2f87447c6cae2f84894c16b6b0a27e5ac0cd30"],
    ["src/process.rs", 330, "39e91134ac79018152732c42706a255062db847a48763bf7796c752c28c2fd85"],
    ["src/process/cgroup.rs", 97, "657cb8e18e51163f0fc18c6c8df4161433fc5056a430bce7c64561e199c9a75f"],
    ["src/process/metrics.rs", 60, "8cf15942f236ece20d06a20e3b785b8c2bbf5c12217af52c4bf6c14354d73d70"],
    ["src/process/native.rs", 90, "5c3e51120862a2b3a94c4a77c7bb18895be9e34ab5b8bac7c619e0a8c557b487"],
    ["src/readline/platform.rs", 292, "6af731f9fdb944823e6e6487c5f0d8167e2eb4dc3c79c0ab4821d461d02b1158"],
    ["src/stream.rs", 8, "9a84901b307268d013b88c18f5b289effafa31708858dee28caacf547e7d6328"],
    ["src/stream/native.rs", 456, "d435236d8307fb059ecbd4b4ada36af50ad71b718de541f8d65e62c364ad1318"],
    ["src/string_decoder.rs", 76, "37efdcf71cf50c19134e031c02a80cea8f69d093ff79df038cc3bd52f209575d"],
    ["src/system/context.rs", 93, "2667811b98db70e260d74e03a60bdb2622f5ee9188063326936aa5fa3ab0ef8d"],
    ["src/system/environment.rs", 51, "fb8420ed88ad1f40d32f85d48163f1777d1530638f4b388f85f7aa405ee254d1"],
    ["src/system/errno.rs", 94, "458e8f158dd4eec05c22a3f8bf82185a728cc80cb470672a7e7fc33929f89a17"],
    ["src/system/host.rs", 56, "27ef03ff7afe2aeb88fce1fdc9803a5d409be3cb803247f0abd10f3a6b02ab19"],
    ["src/system/macos.rs", 218, "caa21f97fb2d6d1ddc960517e51da43e343b374d40c0fadb213bdf597544bf55"],
    ["src/text/base64.rs", 56, "8de96f49df8792bb25e389e3941f1da47b5483900aabe25b8070efc81aa4101c"],
    ["src/text/join.rs", 3, "7c7fc92c4b2aeae692b743a4f5e1a9671b313a63cf5a330032937a262d7a456f"],
    ["src/timers.rs", 50, "604f5c39e36a0610d7fa140e62463b7e671297bcbd292594ecf623942415e233"],
    ["src/timers/handles.rs", 78, "432098def9d983c0d5d4c2f8eaa0e6ffc1621aa5229dc5133621ba26e2693ae9"],
    ["src/timers/tokens.rs", 5, "e3fcea1f61efa0a8819db6801e4dcc88617438c01c56072d2797f7a0735f57d2"],
    ["src/timers/wait.rs", 70, "4e4980e47bc645ec6a45f7484dd161277d31f26b579b20ff84765d0f09a3bbe9"],
    ["src/tls.rs", 149, "e52368fa29cf0399fd25bdec8ef6b46cc801c4181b123fe9c9a3d15aca4ea07e"],
    ["src/tls/handles.rs", 12, "1189c02c3baeb8cdbc60973588521fd784102320d5691cc70fd9baaf19733efd"],
    ["src/url/host.rs", 20, "645c367d672ca042a6e981a56670865d0edfea2ba59241c377cc86601d5e6cff"],
    ["src/url/params.rs", 159, "94bf367d217e79e61d5a59e9cee8af4da09446eb344027f32df2d8dc9dbe076e"],
    ["src/util/decoder.rs", 62, "990e540c459dc5687cd9d8359796bf6b8ab591aeaa5a6cbdb8d2bf91674e9043"],
    ["src/util/labels.rs", 46, "433d4d324ad227659538ec0f388389b8f26c9fe5769796bc01126b073e89cf95"],
    ["src/worker_threads/frames.rs", 480, "9f82c36cd5159243659a6ed1f7479b93ee049736813ed1825f17475328625d44"],
    ["src/worker_threads/native.rs", 270, "0e12b2aa63f33356d6fd42c33af237958a611ab5c7c8121246086b110f82d054"],
    ["src/zlib/deflate.rs", 265, "a47ecad313f67b03b374517ec227b07262b243bde6d5bafb6189c3735bb2779e"],
    ["src/zlib/filters.rs", 246, "3c3712b267ddc4442c62ccef0170c84faef98cd9ee8c472135a7661a5d5a6a70"],
    ["src/zlib/native.rs", 163, "bef32d543d1b8c4039d2507c361925fd74ce4bc312b1602a4f383c24a29a660d"],
    ["test/cost/http.rs", 21, "cd274c2c3cae60bb8ea4b58b2201b20642aba173769b56307f16b3cec3502297"],
    ["test/cost/node.rs", 157, "9cf5dce2a672afc90fa274f1f61abfed70c732b07df6e95d6808e359385ba025"],
];

checkNativeFiles(root, approved, remaining);
if (process.argv.includes("--publish")) {
    const folder = process.cwd();
    const prefix = relative(root, folder);
    assert(!prefix.startsWith(".."), "Run from the package being published");
    const { files } = JSON.parse(readFileSync(join(folder, "package.json"), "utf8"));
    assert(Array.isArray(files) && files.length > 0, "Explicit package contents required");
    const published = files.map(file => {
        assert(/^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*(?:\/[a-zA-Z0-9_.-]+)*$/.test(file)
            && !file.split("/").some(part => part === "." || part === ".."), "Expected an exact package path");
        return join(prefix, file);
    });
    for (const [path] of remaining) {
        assert(!published.some(file => path === file || path.startsWith(file + "/")),
            "Unapproved native file in package " + path);
    }
}
