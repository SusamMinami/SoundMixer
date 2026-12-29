# Gitee 镜像同步

`scripts/sync-gitee.sh` 将本地仓库的 `main` 分支和版本标签同步到已有的 Gitee 仓库。脚本直接使用显式传入的 Gitee URL，不读取 `origin` 或其他 remote，不创建 Gitee 仓库，也不修改本地 Git 配置。

## 安全边界

- **显式目标**。必须通过 `--repo` 传入 `https://gitee.com/<owner>/<repo>`、`git@gitee.com:<owner>/<repo>` 或 `ssh://git@gitee.com/<owner>/<repo>`。URL 可以省略或带有 `.git` 后缀，脚本会规范化为 `.git` 形式。
- **拒绝非 Gitee 目标**。主机必须是精确的 `gitee.com`。脚本拒绝其他域名、`http://`、带端口地址、额外路径、查询参数、片段以及 URL 中的用户名或密码。
- **只推送允许的引用**。推送目标固定为本地 `refs/heads/main` 和符合 `vMAJOR.MINOR.PATCH` 语义化版本格式的本地标签。预发布和构建后缀同样支持，例如 `v1.2.0-rc.1` 和 `v1.2.0+build.5`。
- **绝不强制推送**。`main` 只有在 Gitee 上不存在，或 Gitee 的 `main` 是本地 `main` 的祖先时才会推送。脚本不会添加 `+` refspec，不使用 `--force`、`--force-with-lease`、`--mirror`、`--prune` 或 `--delete`。
- **只读预检**。推送前会检查本地仓库是否完整、本地 `main` 是否存在、远端 `main` 与本地 `main` 的关系，以及每个本地版本标签是否与 Gitee 一致。任何冲突都会在推送前失败。
- **幂等执行**。已经一致的 `main` 和标签会被跳过。只有缺失的标签或可快进的 `main` 会进入推送计划。远端独有的分支和标签不会被删除或改写。
- **可 dry-run**。`--dry-run` 会读取远端引用并输出完整计划，不执行推送。

## 前置条件

本地需要可用的 Git 和 Bash。脚本按 macOS 自带的 Bash 3.2 编写，只使用 macOS 可用的基础命令。

目标 Gitee 仓库必须已经存在并具有推送权限。脚本不会创建仓库，也不会修改仓库可见性、保护分支或成员权限。

脚本只同步已提交的引用。未提交的工作区改动不会被推送，也不会阻止同步。浅克隆会被拒绝，执行 `git fetch --unshallow` 后再运行。

## 认证

### SSH

推荐在 macOS 上使用 Gitee SSH 密钥。将公钥添加到 Gitee 后，直接使用 SSH 地址。

```sh
scripts/sync-gitee.sh --repo git@gitee.com:OWNER/REPO.git --dry-run
```

也支持 `ssh://git@gitee.com/OWNER/REPO.git`。SSH 目标不使用 `GITEE_TOKEN`。

### HTTPS 与 macOS Keychain

HTTPS 目标交给 Git 的凭据机制处理。macOS 上可继续使用 `osxkeychain`，首次认证时按 Git 提示输入 Gitee 用户名和私人令牌。

```sh
scripts/sync-gitee.sh --repo https://gitee.com/OWNER/REPO.git --dry-run
```

不要把用户名、密码或私人令牌写进仓库 URL，也不要写入 Git remote。脚本会拒绝带凭据的 URL，并且错误信息不会回显传入的原始 URL。

### 临时令牌环境变量

需要非交互认证时，可以通过 `GITEE_TOKEN` 提供 HTTPS 私人令牌。`GITEE_USERNAME` 默认为 `oauth2`，如所用令牌需要账户名，可在当前 shell 中显式设置。

```sh
read -r -s GITEE_TOKEN
export GITEE_TOKEN
scripts/sync-gitee.sh --repo https://gitee.com/OWNER/REPO.git --dry-run
unset GITEE_TOKEN
```

令牌只从环境读取。脚本不会把它写入日志、命令参数、Git 配置或磁盘。脚本会在 `mktemp` 创建的私有临时目录中放置一个只读取环境变量的 `GIT_ASKPASS` 辅助程序，该辅助程序在退出时自动删除。使用 `GITEE_TOKEN` 时，本次 Git 调用会清空凭据助手列表，避免令牌被 Keychain 或其他 helper 持久化。不要通过命令行历史传递令牌。

## 用法

先检查远端状态和推送计划。

```sh
scripts/sync-gitee.sh --repo https://gitee.com/OWNER/REPO.git --dry-run
```

确认计划后执行同步。

```sh
scripts/sync-gitee.sh --repo https://gitee.com/OWNER/REPO.git
```

也可使用短参数 `-r` 和 `-n`。

```sh
scripts/sync-gitee.sh -r https://gitee.com/OWNER/REPO.git -n
```

`--repo` 每次只能指定一个地址。脚本不提供默认仓库，也不接受 remote 名称。

## 预检与冲突规则

| 本地与 Gitee 状态 | 行为 |
| --- | --- |
| Gitee 没有 `main` | 推送本地 `main`，创建远端分支 |
| 两边 `main` 相同 | 跳过 |
| Gitee `main` 是本地 `main` 的祖先 | 快进推送本地 `main` |
| 本地 `main` 落后于 Gitee | 失败，要求先拉取并合并 |
| 两边 `main` 已分叉 | 失败，要求先处理历史 |
| Gitee `main` 提交不在本地对象库 | 失败，要求先拉取远端提交 |
| Gitee 没有某个本地版本标签 | 推送该标签 |
| 两边版本标签指向同一对象 | 跳过 |
| 两边版本标签指向不同对象 | 失败，绝不覆盖已有标签 |
| Gitee 存在本地没有的版本标签 | 保持原样，不删除 |
| 本地存在非版本格式标签 | 忽略，不推送 |

`main` 的推送始终使用普通快进。脚本在单个 `git push` 调用中发送全部待更新引用，并显式关闭 `push.followTags` 和子模块递归推送，确保不会附带推送其他分支或标签。

## 本地测试

脚本要求目标地址必须属于 `gitee.com`。不需要访问真实 Gitee 时，可在临时 Git 全局配置中用 `url.<file:///tmp/...>.insteadOf` 将一个测试用 Gitee URL 重写到本地裸仓库，然后使用临时 `GIT_CONFIG_GLOBAL` 运行脚本。

本地测试至少应覆盖以下场景。

- `--dry-run` 只读取远端并输出计划，远端引用保持不变。
- 首次同步只推送 `main` 和语义化版本标签，不推送普通标签或其他分支。
- 连续执行第二次时直接报告已是最新，不再次推送。
- 本地 `main` 新增提交后可以快进同步，已存在且一致的标签保持跳过。
- 本地标签与远端标签冲突时失败，远端标签不被覆盖。
- 本地 `main` 落后或分叉时失败，不使用强制推送。
- 非 Gitee URL、带凭据 URL 和 remote 名称均被拒绝，错误输出不包含令牌。
- 使用 macOS 自带 `/bin/bash -n scripts/sync-gitee.sh` 做语法检查。

完成测试后删除临时裸仓库和临时配置。测试过程中不要向真实 Gitee 仓库执行 push。
