import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";

const input = JSON.parse(readFileSync(0, "utf8"));
const file = input.tool_input?.file_path;
const root = process.env.CLAUDE_PROJECT_DIR ?? process.cwd();
if (!file) process.exit(0);

const relative = path.relative(root, path.resolve(root, file));
if (relative.startsWith("..") || path.isAbsolute(relative)) process.exit(0);
const target = relative.split(path.sep).join("/");

const run = () =>
  spawnSync("prek", ["run", "--files", target], {
    cwd: root,
    encoding: "utf8",
  });

let result = run();
if (result.error || result.status === null) {
  process.stderr.write("prek is not on the PATH, the file was not checked\n");
  process.exit(0);
}
if (result.status !== 0) result = run();
if (result.status === 0) process.exit(0);

process.stderr.write(result.stdout + result.stderr);
process.exit(2);
