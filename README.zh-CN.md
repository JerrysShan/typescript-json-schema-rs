# typescript-json-schema-rs

[English](./README.md)

从 TypeScript 类型声明生成 Draft-07 JSON Schema。命令行、Node.js API 和 Rust 库共用同一个 Rust 生成器，通过 tsrs 解析项目中的类型和跨文件引用。

## 快速使用

首个版本发布后，在 TypeScript 项目中通过 npm 安装。需要 Node.js 20 或更高版本。请保留 npm 可选依赖，以便自动安装对应平台的原生二进制。发布目标包括 macOS、Windows 和 Linux（glibc），每种系统均覆盖 x64 和 arm64。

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

### 验证与发布 npm 包

以下命令打包主包和当前平台的原生包，将它们安装到临时项目，然后验证安装后的 CLI，并通过安装后的 Node.js API 运行完整上游测试：

```sh
npm run pack:native
npm pack --workspaces=false --pack-destination target/npm
npm run test:packed
```

准备发布时，同步更新 Cargo 包、npm 主包、`packages/*` 中六个平台模板和主包 `optionalDependencies` 的版本，并更新两份锁文件。在 GitHub Actions 中配置 `NPM_TOKEN`，该令牌需具备在 CI 中发布这七个包的权限。

手动运行 **npm release** 工作流可在六个平台构建并测试。推送与包版本一致的标签（例如 `v0.1.0`）会在全部测试通过后先发布六个平台包，再发布主包。如果发布中断，可在同一次工作流中重新运行失败的任务，复用已测试的归档文件。发布脚本会核对已发布归档的完整性，再继续补发。
