# typescript-json-schema-rs

[English](./README.md)

从 TypeScript 类型声明生成 Draft-07 JSON Schema。命令行、Node.js API 和 Rust 库共用同一个 Rust 生成器，通过 tsrs 解析项目中的类型和跨文件引用。

## 快速使用

需要 Node.js 20 或更高版本。请保留 npm 可选依赖，以便自动安装对应平台的原生二进制。发布目标包括 macOS、Windows 和 Linux（glibc），每种系统均覆盖 x64 和 arm64。

```sh
npm install typescript-json-schema-rs
```

新建 `user.ts`，声明一个含必填字段和可选字段的类型：

```ts
export interface User {
  /** 显示名称 */
  name: string;
  email?: string;
}
```

为 `User` 生成 Schema：

```sh
npx typescript-json-schema-rs user.ts User --required --noExtraProps --out user.schema.json
```

打开 `user.schema.json`，可以看到两个字段的类型都是 `string`，只有 `name` 出现在 `required` 中，且对象不允许额外字段。省略 `--out` 即可将结果输出到终端。

## 功能介绍

- **输入与类型选择。** 支持单个 TypeScript 文件、加引号的 glob 表达式和 `tsconfig.json`。可以指定类型名、使用 `Contract.Model` 这样的命名空间限定名，或传入 `"*"` 生成全部声明。
- **类型解析。** 支持字面量、枚举、判别联合、交叉类型、元组、泛型实例，以及从父类继承的成员。跨文件类型和递归结构可以通过 Draft-07 的 `definitions` 和 `$ref` 表示。
- **生成选项。** `--required` 将非可选字段列为必填，`--noExtraProps` 禁止没有索引签名的对象接受额外字段。两者默认关闭。`--topRef` 让根节点引用定义，`--aliasRefs` 为具名类型别名生成可复用的定义。
- **JSDoc 注解。** 注释正文可作为字段描述，`@minLength` 等标签可添加校验约束，`@ignore` 可排除成员。若注解使用 `require(...)` 从 TypeScript 模块加载值，可启用 `--tsNodeRegister`。

在 Node.js 中也可以生成同一份 Schema：

```js
const { getProgramFromFiles, generateSchema } = require("typescript-json-schema-rs");

const program = getProgramFromFiles(["user.ts"]);
const schema = generateSchema(program, "User", { required: true, noExtraProps: true });
console.log(JSON.stringify(schema, null, 2));
```

## 开发指南

### 构建与测试

在仓库根目录使用稳定版 Rust 工具链、Node.js 和 npm。首次运行上游测试时，脚本会通过 `curl` 从 GitHub 下载固定提交的源码，并使用 `tar` 解压。

```sh
npm ci
cargo run -- tests/fixtures/tsconfig.json Response --required
cargo test --locked
npm run test:upstream
cargo clippy --locked --all-targets -- -D warnings
```

兼容性验收通过 Node.js 绑定调用本项目的 Rust 生成器，执行上游提交 `9ec6bfce` 的全部 146 个测试，沿用原始输入、配置、预期 Schema 和断言。检查器固定为 `tsrs@7.1.0-beta.tsrs5`。[上游测试源码](https://github.com/YousefED/typescript-json-schema/tree/9ec6bfce595a7b96d18a11ac12bed3f155f97bf2/test)

在 Rust 中可导入 `typescript_json_schema_rs::{generate_schema, Settings}`，向 `generate_schema` 传入输入路径、类型名称和配置。若需指定检查器，可将 `TS_RUST_BIN` 设为其可执行文件路径，并保留随附的标准库。npm CLI 和 Node.js API 也支持通过 `TJS_RS_BIN` 指定生成器。

### CLI 性能对比

在这台机器上，每次从命令行启动并生成一份 Schema，简单类型 `Person` 的耗时从上游的 661 ms 降至 112 ms。当根类型引用 250 个不同模型时，两者耗时接近，分别为 706 ms 和 648 ms。下表使用两个项目已发布的 npm 包。[typescript-json-schema 0.68.0 上游源码](https://github.com/YousefED/typescript-json-schema/tree/9ec6bfce595a7b96d18a11ac12bed3f155f97bf2)

| 输入 | typescript-json-schema-rs 0.1.0 | typescript-json-schema 0.68.0 | 上游耗时 / Rust 耗时 |
|---|---:|---:|---:|
| `Person` · 一个带注解的字符串字段 | 112 ms | 661 ms | 5.88× |
| `Feed` · 跨文件引用 `Page<Person>` 和递归类型 `Tree<number>` | 135 ms | 762 ms | 5.64× |
| `Catalog` · 合成根类型引用 250 个各含三个字段的接口 | 648 ms | 706 ms | 1.09× |

**测量方法。** 环境为 macOS 14.6.1 x64、Intel Core i7-9750H、32 GiB 内存、Node.js 25.9.0。两个 CLI 使用相同的严格模式 ES2020 项目和 `--required --noExtraProps`。每次启动新进程，从启动计时至输出 JSON 完成，包含类型检查。每组输入先为两个 CLI 各预热两次，再各测八次，每轮交换执行顺序。表中耗时取中位数，倍率按未取整的中位数计算。这些数据适用于单次 CLI 调用。在常驻 Node.js 进程中复用已编译项目时，需要单独测量。

脚本在计时结束后逐轮对解析出的 JSON 做深度相等检查。另测了仓库的 `Response` 样例：对于 `metrics: Record<string, number>`，在上述选项下，Rust 生成的 Schema 允许任意键对应数值，上游生成的 Schema 会拒绝非空映射。脚本会报告这处差异，该样例未计入耗时表。

在源码仓库根目录执行以下命令，可将两个发布版安装到独立目录并复测。脚本会打印每次测量的毫秒数。

```sh
npm install --prefix ./target/benchmark typescript-json-schema-rs@0.1.0 typescript-json-schema@0.68.0
node scripts/benchmark.cjs
```

### 验证与发布 npm 包

以下命令打包主包和当前平台的原生包，将它们安装到临时项目，然后验证安装后的 CLI，并通过安装后的 Node.js API 运行完整上游测试：

```sh
npm run pack:native
npm pack --workspaces=false --pack-destination target/npm
npm run test:packed
```

准备发布时，同步更新 Cargo 包、npm 主包、`packages/*` 中六个平台模板和主包 `optionalDependencies` 的版本，并更新两份锁文件。在 GitHub Actions 中配置 `NPM_TOKEN`，该令牌需具备在 CI 中发布这七个包的权限。

手动运行 **npm release** 工作流可在六个平台构建并测试。推送与包版本一致的标签（例如 `v0.1.0`）会在全部测试通过后先发布六个平台包，再发布主包。如果发布中断，可在同一次工作流中重新运行失败的任务，复用已测试的归档文件。发布脚本会核对已发布归档的完整性，再继续补发。
