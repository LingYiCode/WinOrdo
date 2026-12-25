# WinOrdo · 时序

<img src="assets/winordo.png" width="72" alt="WinOrdo 守时鸮">

[![Windows CI](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml) · [下载 Windows x64 便携版](https://github.com/LingYiCode/WinOrdo/releases/tag/v0.2.4) · [AGPL-3.0](LICENSE)

**把桌面上的应用图标拖进 WinOrdo，松开就能看到关联的 Windows 服务。** 不用事先知道服务名，也不用启动应用。遇到黑窗闪过或电脑突然卡顿，还能对照计划任务、活动时间和服务资源，查看停止服务会影响谁。

**0.2.4 预览版**面向 Windows 10 / 11 x64。使用 Rust、GPUI、GPUI Kit 和 windows-rs，运行时无需浏览器、WebView、网络账户或常驻代理。打开应用只读本机清单，捕捉窗口和修改系统配置均需由用户主动发起。

[快速上手](docs/quickstart.txt) · [6 秒拖放演示](assets/app-drop.mp4) · [设置交互实录](assets/settings.mp4) · [后台排查实录](assets/investigation.mp4) · [本地验证与已知限制](docs/verification.md)

![拖入 Clash Verge 快捷方式后，应用进程和关联服务分别显示](assets/app-services.png)

## 从遇到的问题开始

| 遇到的情况 | 操作 | 如何判断 |
| --- | --- | --- |
| 这个应用装了哪些后台服务 | 把桌面快捷方式或程序文件拖进窗口。也可以按 `Ctrl+O` 选择应用。 | 上方显示主程序，下方列出关联服务，包括已停止和已禁用的服务。点“查看服务”可核对详情。 |
| 程序关了又自己启动 | 拖入程序文件，或按 `Ctrl+K` 输入完整文件名。只知道现象时可搜“关了又开”。 | 先核对路径，再看服务启动类型、任务触发器和真实日志。只知道文件名时，同名程序都可能出现。 |
| 明明有这项服务却搜不到 | 查看当前筛选隐藏了几项。保留搜索词并清除筛选，再核对状态。 | “已停止”和“已禁用”是两个条件，前者看运行状态，后者看启动类型。 |
| 黑窗一闪而过 | 按 `Ctrl+K` 输入“黑窗”，回车查看最近 5 分钟、15 分钟或 1 小时的活动。如果能复现，点“捕捉 5 分钟”。 | 对照窗口出现时间、程序、PID、触发记录和运行结果。仅时间接近时保留未知。 |
| 电脑刚刚卡过 | 在概览切换到 CPU 或内存，拖选卡顿时段，查看平均值、峰值和“同一时段的活动”。 | 对比当时各服务宿主的用量，双击核对当前服务。只覆盖本次运行中可采到的时刻。 |
| 一个 `svchost.exe` 占用很高 | 按 `Ctrl+K` 输入“卡顿”，在资源表中选“仅共享”，按 CPU、工作集或峰值排序。 | 共享进程的数值是合计。选中一行即可查看共同使用该进程的服务。 |
| 停掉一项服务会影响谁 | 先在服务管理里选中目标，点“查看依赖 → 影响范围”。点“运行中”查看关联项，再按服务名查路径。 | 箭头始终指向所需服务。跨页、跨折叠分支查找一条最短路径，不会执行停止操作。 |
| 电脑开机慢或任务经常失败 | 按 `Ctrl+K` 输入“开机自启动”或“执行失败”。 | 分别打开第三方自启动服务建议或失败记录。请核对厂商、路径和触发条件。 |

[闪窗排查](assets/trace.png) · [区间回看](assets/usage-range.png) · [影响路径](assets/impact-path.png) · [筛选解释](assets/filtered-result.png) · [快速跳转](assets/quick-jump.png)

## 使用便携版

从 [Releases](https://github.com/LingYiCode/WinOrdo/releases) 下载以 `-windows-x64.zip` 结尾的文件。每个版本提供 `SHA256SUMS.txt` 用于核对下载内容。页面中的 Source code 压缩包供开发者使用。

1. 在 Windows 10 或 11 x64 上把发行包完整解压到自己可写的本地目录，双击 `WinOrdo.exe`。首次打开不要求管理员权限。升级前关闭旧版并保留原有的 `winordo-data` 目录。
2. [首次引导](assets/app-drop-guide.png)第一步可选择中文或英文、外观和页面动效，[第二步](assets/guide-goals.png)可选卡顿、闪窗或服务影响，也可以只调整列表密度。按数字键 `1`、`2`、`3` 或点击选项，再选一次取消。完成后进入所选页面。跳过不会自动开启捕捉或执行系统操作。按 `F1` 或在右上角“设置”里打开“首次使用引导”重看。
3. 使用顶部导航或 `Ctrl+K` 快速跳转，`Ctrl+F` 搜索当前页面。按 `Alt+←` 返回之前的筛选和浏览位置。返回时不会恢复批量勾选或待提交操作。
4. 先查看右栏详情。修改时核对目标、程序、账户、影响范围和跳过的项目。在确认页点“确认执行”才会提交到 Windows。
5. 在“配置快照”查看结果，选择单项或同一批快照，再点“预览恢复”。恢复也需要确认。

Windows 可能限制受保护服务、任务或事件日志的访问。程序沿用当前用户的权限，操作被拒绝时会显示错误。仅在确实需要并且信任程序及输入文件时，以管理员身份重新打开。预览版未做代码签名。

### 设置与刷新

按 `Ctrl+,` 打开设置，左侧选分类，右侧显示当前内容。可以用 `↑` 和 `↓` 切换，按 `Home` 或 `End` 到首尾。返回设置会保留本次打开的分类，`Alt+←` 和 `Alt+→` 可在浏览记录中回退或前进。按 `Ctrl+K` 搜索“页面动效”或“刷新间隔”也能直接打开相应分类。

![页面动效与切页预览](assets/settings-motion.png)

- **外观与语言**提供跟随系统、浅色和深色的预览，可切换中英文和紧凑列表。
- **页面动效**可选跟随系统、流畅动画或减少动效。按 `←` 和 `→` 切换模式，按 `Enter` 或点“切换预览”对比两张示例列表。预览不会运行服务或任务。跟随系统时，切回 WinOrdo 会重新读取 Windows 的动画偏好。
- **列表刷新**默认手动，可选 15 秒、30 秒、1 分钟或 2 分钟。选择新间隔后从当下计时，切回手动会取消待执行的定时读取。按 `F5` 随时刷新，在这一页也可按 `Enter` 或点“立即刷新”。读取结束后开始下一轮，同一时间只读取一份清单。
- **快捷键**按设置、全局导航、列表与工具分组。首次引导固定在菜单底部，也可按 `F1` 重看。
- **本地数据**说明本机文件的用途并提供数据目录路径。调整偏好后会自动保存，写入失败时保留原选项。

[外观预览](assets/settings-appearance.png) · [列表刷新](assets/settings-refresh.png) · [英文深色界面](assets/settings-dark.png)

窗口最小化、引导或对话框打开、使用快速跳转或正在执行操作时，定时读取会暂缓。返回后如果已经到期，最多补一次。读取失败会保留原列表和上次成功时间。资源用量仍约每 3 秒独立采样。手动模式只关闭定时读取，打开应用、进入需要最新数据的工具及操作后核对仍可读取清单。

在活动历史和系统优化中，刷新会查找刚才的选中行，并尽量保持当前阅读位置。停在列表顶部且没有选中行时，仍会看到最新记录。若选中项已经消失或无法唯一匹配，请重新按方向键选择，再按 Enter 打开详情。

主页面用约 215 毫秒的位移和渐显，设置分类用约 180 毫秒的上下过渡。引导翻页约 300 毫秒，表盘、插画与指示同步变化。连续切换时，导航标记会从当前位置接着移动。输入、滚动、采样与倒计时不会触发重新切页。选择“减少动效”会直接显示新状态，仍可看到焦点和选中的选项。

### 查一个应用的所有关联服务

1. 把本机桌面快捷方式（`.lnk`）或主程序（`.exe`）拖到窗口里。一次拖一个，看到文件名后松开。中途移出窗口会取消查询。首次引导也接受拖放，查询成功后会跳过引导。程序没打开时，也可以把文件拖到 `WinOrdo.exe` 上。
2. 上方显示应用图标、主程序路径和查询时能确认的进程。下方显示服务状态、启动类型、服务进程与匹配依据。只找到一个就展开显示，找到多个就用[表格](assets/app-services-list.png)列出。按 `F5` 更新状态。
3. 例如，Clash Verge 的主程序是 `clash-verge.exe`，服务使用另一个目录里的 `clash-verge-service.exe`。两个进程可以各自运行。点“查看服务”或表格行可直接定位到服务管理，按 `Alt+←` 回到查询结果。

#### 怎样判断关联

路径相同表示服务配置直接使用这个文件。产品信息、安装目录、服务名或服务目录名相符时会列为可能关联，单凭同一厂商不会匹配。完整路径已知时，其他位置的同名副本会单列。清单只覆盖可读取的 Windows 服务，权限受限、服务改名、外部启动器或缺少产品信息都可能影响结果。普通后台进程也可以独立运行。

#### 拖放不可用时

按 `Ctrl+O` 选择应用，或在顶部搜索框粘贴本地程序路径并按 `Enter`。也可以按 `Ctrl+K` 输入完整文件名查名称。单独的 `.ico` 图片、网页快捷方式、网络路径和没有本地目标的商店应用图标无法定位程序。建议以普通权限打开 WinOrdo。[Windows 会限制普通窗口向管理员窗口拖放文件](https://learn.microsoft.com/en-us/windows/desktop/com/the-com-elevation-moniker)。

#### 读取范围

WinOrdo 只读取[快捷方式保存的目标](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishelllinkw-getpath)、本机程序版本信息与[内嵌图标](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shdefextracticonw)，再与当前服务清单和同名进程的完整路径比对。不会执行文件、运行快捷方式中的参数或修改服务。查询不会写入配置快照。

### 程序反复启动时怎么查

查到直接引用程序或同名文件的[计划任务](assets/app-services-tasks.png)或任务日志时，结果页会提供对应入口。有完整路径时可用“仅路径相同”排除同名文件。用上下键查看摘要，点击或回车核对详情。

检查范围包括服务宿主与服务模块、任务的直接执行动作，以及可用任务日志中事件 129、200 的程序字段。同一次执行可能留下多条日志。启动目录、注册表启动项、命令参数和脚本内容不在检查范围内。配置引用不能单独证明某次启动的原因。

### 回看一次卡顿

- 在概览或服务资源表点选时刻，或沿 CPU、内存曲线拖选连续采样。可拖动任一端点，用 `←`、`→` 逐点移动或按住 `Shift` 调整范围。单点下“峰值”回到整张图的峰值，选区内则只查选定时段。
- 区间内按 PID、进程创建时间和服务清单分组。已退出的进程仍可显示。服务组合发生变化会分行。均值只使用有效读数，零值正常参与计算。无法核实身份的观测不参与区间合并。点击表格下方的行峰值定位该宿主的峰值时刻。
- “同一时段的活动”按选中区间查询，单点前后各留 5 秒，还可再向两侧各延长 30 秒。时间重合只能提供线索。“返回资源表”回到原时段，历史数据已淘汰时会明确提示。点“返回实时”继续查看新样本。

### 展开和收起依赖分支

- 鼠标移到节点或右侧的圆形按钮，可以预览相关连线。点 `+` 展开，点 `−` 收起。也可以选中节点后按 `Ctrl+/`。没有选中节点时，此快捷键作用于根服务。叶节点和单条路径视图没有折叠按钮。
- 收起时，节点内的数字表示该分支的直接关联数。展开后，多页分支显示当前页和总页数。收起只改变画布，重新展开保留下级的展开状态和页码。默认每页最多 5 项，较矮窗口每页最多 3 项。[大分支分页示例](assets/branch-paging.png)中，根节点用图右上角翻页，选中下级分支后用右下角翻页。
- 展开和收起约 240 毫秒。在小窗口中，[展开](assets/compact-open.png)与[收起](assets/compact-folded.png)时会尽量让按钮留在鼠标下方。只有新增节点放不下时，画布才会为分支腾出空间。拖动节点或画布可手动调整布局，按住 `Ctrl` 滚动缩放。“适应画布”重置手动移动和缩放，保留展开状态。
- 在“影响范围”点击“运行中”，只列出当前运行的直接和间接关联服务。路径保留中间节点。“所需服务”中的“待核查”汇总停止、暂停、禁用、文件缺失或信息不全的依赖。按需启动的服务处于停止状态也可能正常。
- “查找关联”始终从已读取的完整关系中寻找路径。折叠和翻页不会减少影响范围统计，也不会启停服务。

## 页面与数据边界

| 页面 | 可以做什么 |
| --- | --- |
| 系统概览 | 查看运行、停止、禁用数，最近活动、未来任务、失败及待排查项。点击概览卡片直达相应筛选。切换活动、CPU 和内存图。 |
| 查应用服务 | 拖入桌面快捷方式或主程序查看关联服务、匹配依据和当前状态，按需核对计划任务与日志。 |
| 服务管理 | 查看账户、命令、宿主 PID、资源、厂商和离线签名结果。拖动分隔线调整详情宽度。可从运行服务直接定位到实时资源表。按 SCM 允许的能力启动、停止、重启、暂停、恢复，或更改自动、延迟自动、手动、禁用。 |
| 服务资源表 | 七列虚拟表格，支持固定首列、拖动列宽、双击分隔线自适应、列头排序、暂停和回看。合计和条形只统计筛选结果。各列按当前最大值缩放。单点行内曲线展示截至该时刻的最近 20 次 CPU 采样，区间模式只画选中的时段。 |
| 计划任务 | 浏览可读目录下的任务，包括隐藏任务。按一次、每天、每周、登录时创建，使用原始 XML 编辑或导入，支持导出、启用、禁用、运行、停止和删除。 |
| 执行日历 | 日、周、月视图中区分历史记录与预计时间。点击日程打开任务，查看同分钟启动的不同任务和高频项目。 |
| 依赖关系 | 切换所需服务与影响范围，展开、收起或分页浏览各分支，并可设为中心。引用的驱动仅作为依赖节点展示。 |
| 活动历史 | 搜索时间、任务名、事件编号或执行实例，筛选失败、开机或登录触发、程序启动等记录。点击查看来源、返回码和相关事件。 |
| 系统优化 | 提示文件缺失、近期服务异常、疑似重复任务、频繁启动和第三方自启动服务。仅提供排查建议，不会自动清理。 |
| 配置快照 | 保存单项、所选项或全部可读配置，导入和导出 JSON，查看差异和执行状态，按批次预览恢复。 |
| 设置 | 侧栏分五个分类。可预览动效、查看上次与下次刷新时间、调整显示和查看本地数据位置。 |

[查看服务管理](assets/services.png) · [查看任务创建表单](assets/new-task.png) · [深色英文小窗口](assets/impact-dark.png)

### 闪窗排查的证据与隐私

- 回看时只读取现有记录。开启[窗口事件观察](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook)后，Windows 会通知 WinOrdo 顶层窗口的出现与关闭。最多 5 分钟或 100 条，切换页面仍可在页脚停止。界面保留最近 100 条，可手动清空，退出后全部丢弃。
- 只记录 5 秒内消失的可见顶层窗口，过滤自身、菜单和工具窗口等。记录时间、时长、PID、可读的进程路径和终端宿主标记。不读取窗口标题、屏幕内容或键盘输入。捕捉记录不写入历史库。
- 在出现时间前后各 5 秒内查找活动，优先展示启动进程号和完整程序路径一致的记录。任务计划程序的引擎 PID 不作为启动进程号。同一任务的不同运行实例分开处理。日志中的启动程序优先于当前配置。
- 时间接近、相同文件名或相同宿主都不足以确定来源。极短窗口、受保护进程、其他会话、未启用的任务日志及已关闭的窗口会限制结论。终端宿主可能只是显示窗口的一方。

### 如何理解结果

- 成功率按每个任务的上次已知结果计算。零返回值计为成功，非零返回值需结合程序约定解释。未运行、正在执行、排队和调度器状态码不计入分母。提交“立即运行”成功只说明调度器已接受请求。
- 活动来自近 7 天的 System 和 TaskScheduler/Operational 日志，每个通道最多读取 1,024 条。任务日志不可用时会明确提示，最多补充每项任务的上次运行属性。程序不会开启系统日志。仅在路径和实例编号都相同时串联事件。当前命令可能与历史配置不同，无法从记录确认的弹窗来源会标注未知。
- 日历以本地时间展示。未来时间来自调度器的下次执行时间及日历、时间触发器查询。电源条件、登录、事件和随机延迟会影响实际执行。单个任务每个视图最多取 8,192 次，视图总上限为 65,536 次，截断和不可读都会提示。同分钟启动表示潜在冲突。
- CPU 和工作集按可读宿主进程采样，共享 PID 在汇总中只算一次。约每 3 秒采样，最多保留近 60 个时点。多进程环境按累计 12,000 行提前淘汰旧时点，至少保留最新一次。采样中断后重新累计。暂停仅冻结表格，切回实时视图可看最新样本。当前清单按设置刷新，按 F5 可立即刷新。服务来源由文件路径和厂商元数据推断。签名检查只校验本地嵌入式签名，不联网查询吊销信息，也不涵盖所有系统目录签名。
- 优化列表按近 1 小时至少 12 次真实任务启动、近 24 小时可关联的服务错误等条件提示。远程、相对或无法确定的路径保留未知。缺少文件是排查线索，不能据此断定软件已卸载。依赖组和权限可能限制影响分析，停止服务不会连带强停其他服务。

### 修改、备份与隐私

- 写入前在 SQLite 提交包含原配置的待处理记录，再重新读取目标并核对配置及相关状态。备份失败或配置已变化会阻止提交。调用 Windows 后回读并记录结果。进程意外退出留下的“待核实”记录需先核对 Windows 当前状态。
- 批量修改逐项完成，可能部分成功。可选择完成当前项后停止。自动备份按每次确认分组，“选择同一批快照”仅勾选成功项，失败或待核实项需单独查看。服务快照只恢复启动类型，程序路径和账户用来识别服务。任务快照保存 XML 与启用状态。新建任务只允许从匹配的本地成功创建记录撤销，导出该记录时保存注册后的任务定义。
- 新任务使用已有文件夹。模板按登录用户的普通权限运行。导入绝不静默覆盖同名任务。程序不收集密码，不支持重新注册或删除需保存密码、包含自定义安全描述符的定义。注册时忽略注册触发器。运行过的程序、进程状态、已发生的外部影响、任务历史和权限无法通过配置快照完整回退。
- 偏好保存在程序旁的 `winordo-data/config.toml`，引导状态、列表密度和动效选择保存在 `winordo-data/interface.toml`。历史与快照保存在 `winordo-data/history.sqlite3`。保存位置必须可写。数据库和导出的配置以明文保存，可能含账户、路径或敏感命令参数。请限制目录访问，转移备份前检查内容。导出使用新文件名，不直接覆盖已有文件。
- 任务 XML 支持 UTF-8 和 UTF-16，转换后上限 4 MiB。JSON 备份格式版本为 1，最多 10,000 条、64 MiB。导入备份只写本地快照库，恢复时须另行确认。

## 快捷键

| 按键 | 功能 |
| --- | --- |
| Ctrl+K / Ctrl+F | 快速跳转到页面、设置分类、服务、任务或排查建议 / 聚焦当前页搜索框 |
| Ctrl+1 至 Ctrl+8 | 按顶部顺序切换八个主要页面 |
| Ctrl+Tab / Ctrl+Shift+Tab | 向后或向前轮换主页面 |
| Alt+← / Alt+→ | 后退或前进 |
| ↑ ↓ / Page Up、Page Down / Enter | 移动选择、翻页或打开选中项，具体行为取决于当前视图 |
| Ctrl+, / F1 | 设置 / 重新查看引导 |
| 设置内 ↑ ↓ / ← → / Enter | 切换分类 / 更改动效或间隔 / 切换预览或立即刷新 |
| Ctrl+/ | 在依赖全图展开或收起选中分支 |
| Ctrl+O | 选择本地应用，查看关联服务 |
| ← → / Shift+← → | 在资源表中移动采样点或调整区间，搜索框有焦点时仍用于编辑文本 |
| Ctrl+N | 新建计划任务 |
| F5 / Ctrl+R | 重新读取本机清单 |
| Esc | 返回编辑、关闭对话框、清空搜索或取消选择 |

## 从源码构建

使用 Windows x64、Rust 1.100 或更高版本的稳定工具链、Cargo、rustfmt 和 Clippy。常规 MSVC 环境需 Visual Studio Build Tools 的“使用 C++ 的桌面开发”和 Windows SDK，包含资源编译器和 `fxc.exe`。也可用 x86_64-pc-windows-gnu 工具链，配套 x64 MinGW-w64 的 GCC 和 windres。SQLite 由 rusqlite 编译并链接。

在项目根目录打开 PowerShell。先确认环境并按锁文件获取当前平台依赖。第一次获取依赖需要访问 Cargo 仓库。

```powershell
rustc -V
cargo -V
cargo fetch --locked --target ((rustc -vV | Select-String '^host: (.*)$').Matches[0].Groups[1].Value.Trim())
```

如果没有 `fxc.exe`，在同一 PowerShell 会话中先运行以下可选脚本。它从 Cargo 元数据定位锁定的 GPUI 渲染器，用 Windows 自带的 D3DCompiler_47 编译 HLSL，并为当前会话设置 `GPUI_SHADERS_DIR`。已有 SDK 着色器编译器时可跳过。

```powershell
.\scripts\prepare-shaders.ps1
```

构建、测试和运行预览版。按系统策略允许的方式运行本地脚本即可，不需要改变系统执行策略。若自定义了 `CARGO_TARGET_DIR`，请相应更换下方的输出路径。

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --locked
.\target\debug\winordo.exe
cargo build --release --locked
.\target\release\winordo.exe
```

缓存完整后可为 Cargo 命令添加 `--offline`。运行程序无需 Rust 和构建工具。Windows 测试会读取本机 SCM、调度器、事件和进程数据，并在内存中调用调度器解析 XML。快捷方式测试会在临时目录创建并删除指向测试进程的快捷方式，核实目标路径、进程匹配和文件内容。闪窗测试只观察测试进程自己的短时窗口。写入与恢复测试使用内存后端和临时数据库，测试不会更改实际服务或注册、删除任务。

### 自动构建与发布

[Windows CI and Release](.github/workflows/windows.yml) 在提交到 `main` 和向 `main` 提交 PR 时检查版本信息、格式、Clippy 和 Windows 测试。打包使用 Rust 1.100.1、Windows x64 MSVC，常规测试任务只读仓库。

1. 发布前同步更新 `Cargo.toml`、`Cargo.lock`、`assets/winordo.rc`、`docs/quickstart.txt` 和本文的版本号。更新依赖时检查 [补充许可](assets/LICENSE-SUPPLEMENT)。
2. 在 [Actions](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml) 选择 **Run workflow**。版本标签留空时仅生成供测试的压缩包，在当次运行的 Artifacts 区域保留 14 天。
3. 正式发布时，选择 `main` 并填写与项目版本一致的新标签，例如 `v0.2.4`。也可以直接推送对应的 `vX.Y.Z` 标签。两种方式选一种即可。检查和打包通过后，独立任务会发布便携包和校验文件。手动发布不会移动已有标签或覆盖已有 Release。

也可以在本地完成上面的 Release 构建后运行以下命令。自定义 Cargo 输出路径时，第二条命令的 `-Executable` 应指向实际的程序文件。

```powershell
.\scripts\package.ps1
.\tests\package.ps1 -Executable .\target\release\winordo.exe
```

[打包脚本](scripts/package.ps1) 只收录程序、使用说明和许可材料，输出到 `target/packages`。[校验脚本](tests/package.ps1) 核对 SHA-256、归档文件清单、程序和许可内容。

### 应用图标

标题栏和引导使用内嵌的 PNG，资源管理器和任务栏使用多种尺寸的 ICO。仓库已包含构建所需的图标。

### 测量

以下命令在本机测量搜索、窗口和空闲指标。窗口测试需要可交互的 Windows 桌面。脚本将指定的程序复制到独立临时目录，启动不抢焦点的窗口，只向所启动的进程发送测试消息。退出后清除临时目录。请勿操作、最小化或关闭测试窗口。

```powershell
cargo run --release --locked --example search
.\scripts\measure.ps1 -Exe .\target\release\winordo.exe -Seconds 15
.\scripts\measure.ps1 -Exe .\target\release\winordo.exe -Seconds 15 -FirstRun
.\scripts\measure.ps1 -Exe .\target\release\winordo.exe -Seconds 190
.\tests\search-window.ps1 -Exe .\target\release\winordo.exe -Rounds 20
.\tests\search-window.ps1 -Exe .\target\release\winordo.exe -CheckSettings
```

- [匹配基准](examples/search.rs)报告本机清单及重复扩展的万条数据的匹配耗时，另测快速跳转高亮和活动索引。计时不含加载、按键和绘制。
- [窗口测量](scripts/measure.ps1)只在内存中观察应用窗口的像素，估算首次出现内容的时间。默认跳过引导，`-FirstRun` 测新用户看到的引导页。等待 5 秒后测工作集、私有提交和按逻辑处理器数归一化的 CPU。190 秒测量另比较起止各 15 秒的平均工作集，覆盖资源历史轮换。脚本不会清空系统缓存或修改系统设置。
- [窗口回归](tests/search-window.ps1)检查首次跳过、前后切换、偏好保存、完成和重播，然后重启并在 `windows` 和 `windows~` 之间切换，验证退格、Esc 和列表刷新。耗时包含消息投递与 `PrintWindow` 观测开销。若清单没有匹配 Windows 的条目或未及时读完，测试会失败。
- `-CheckSettings` 在 880 × 590 的测试窗口验证动效预览、方向键、写入失败回退、F5 重置倒计时、自动刷新、取消定时、立即刷新和引导返回。包含实际等待刷新间隔的时间。

在独立构建目录测量 GPUI 绘制和转场。编译后依次测量搜索、主页面和设置分类切换、引导翻页和依赖分支收放。测试程序只有在脚本设置 `WINORDO_FRAME_METRICS=1` 时才在临时目录生成统计文件。后台测试窗口在此模式下解除 GPUI 对非活动窗口的 30 Hz 限制，保留系统低电量及温度限制。常规发行版不包含这个测量模块。

```powershell
cargo build --release --locked --features frame-metrics --target-dir target\metrics
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -SkipGuide -MeasureFrames -Rounds 48
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureNavigation -Rounds 4
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureNavigation -ReducedMotion -Rounds 2
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureSettings -Rounds 3
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureSettings -ReducedMotion -Rounds 2
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureInteractions -Rounds 4
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureInteractions -ReducedMotion -Rounds 2
```

`-MeasureSettings` 每轮使用方向键往返五个分类，`Settings` 中记录八次切换。使用 `-MeasureInteractions` 时需要至少 880 × 580 个逻辑像素和一项可读的服务依赖。测试仅在内存中定位窗口内蓝色根节点，并在相同位置反复点击分支按钮。统计结果的 `Guide` 和 `Branches` 分别列出完成次数、中间帧数以及连续帧的间隔。

## 工程与许可

- [src/native](src/native) 封装 SCM、任务计划程序 COM、事件日志、文件信息、服务宿主采样和短时窗口观察。Tokio 工作线程执行系统访问，窗口观察使用独立消息循环。
- [src/ui](src/ui) 提供 GPUI 页面与虚拟列表。[interaction.rs](src/interaction.rs) 处理引导、浏览记录和快速跳转。[dependency.rs](src/dependency.rs) 负责分层布局和路径查找。
- [usage.rs](src/usage.rs) 维护进程采样历史。[investigation.rs](src/investigation.rs) 关联窗口、日志和任务实例。[analysis.rs](src/analysis.rs) 实现日历、依赖与排查规则。
- [changes.rs](src/changes.rs) 管理操作计划、确认与回读。[store.rs](src/store.rs) 管理备份和历史。[tests](tests) 覆盖分析、配置安全、XML 往返和只读 Windows 集成。

WinOrdo 使用 GPUI 0.3.0 和 [GPUI Kit](https://github.com/longbridge/gpui-kit) 1.1.0（Apache-2.0）绘制原生界面。快速跳转使用 [nucleo-matcher](https://docs.rs/nucleo-matcher/0.3.1/nucleo_matcher/)（MPL-2.0）进行模糊匹配。

Copyright © 2026 WinOrdo contributors. WinOrdo 的项目代码采用 [GNU Affero General Public License v3.0](LICENSE)（`AGPL-3.0-only`）。

顶部图标来自 [Microsoft Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons)，保留 [Fluent 许可](assets/LICENSE-FLUENT)。其他图标保留 [Lucide 与 Feather 许可](assets/LICENSE-LUCIDE)。依赖各自的许可和源码链接随便携包附在 `notices` 目录中。
