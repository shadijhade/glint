<div align="center">

<img src="crates/glint/installer/logo.svg" width="112" alt="Glint 标志">

# Glint

**不让你等待的 Windows 文件管理器。**

文件夹在毫秒内打开，每个文件夹都显示大小，任何磁盘上的任何文件边输入边出现。<br>
用 Rust 编写的原生 Windows 应用。免费、开源，不需要账号。

**[下载安装程序](https://github.com/shadijhade/glint/releases/latest/download/Glint-setup.exe)** · [Microsoft Store](https://apps.microsoft.com/detail/9NQLRJ3HF1C9) · [官网](https://glint.rafd.tech/) · [English](README.md)

<picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/demo-zh-still.webp"><source type="image/avif" srcset="screenshots/demo-zh.avif"><img src="screenshots/demo-zh-still.webp" alt="中文界面的 Glint 1.0 演示：滚动滚轮，照片列表变成越来越大的缩略图；归档文件夹里每个文件夹都显示大小，再画成磁盘占用图；边输入边找到文件；按空格键快速预览 PDF、表格、代码、图片和视频；三个文件夹共用一个标签页；窗口换上 92 款主题中的六款；13 个插件中的三个：旋转 3D 模型、整理 PDF 页面、编辑照片" width="100%"></picture>

</div>

> 这是一份简要的中文介绍，完整的说明、基准测试和全部快捷键见 [英文 README](README.md)。Glint 的界面跟随 Windows 的显示语言自动显示中文（由 Helius 翻译），也可以在 **设置 → 外观 → 界面语言** 里选择，中文文件名、中文搜索和中文输入法也都可以正常使用。
>
> **1.3.2** 带来了大家在 1.3 之后提出的第一批建议：`Alt+S` 可以把侧边栏收起成一列图标，再按一次展开；拖动文件经过文件夹时，可以让文件夹保持不打开（**设置 → 文件**）；状态栏的创建日期、修改日期和按钮可以分别显示或隐藏（**设置 → 布局**）；重命名长文件名时，输入框会自动变宽；界面新增乌克兰语（由 VoronUA1 翻译）。同时修复了关闭 Glint 的文件对话框之后，浏览器跑到其他窗口后面的问题；电脑装有 NVIDIA 显卡时，10 位视频（例如 iPhone 拍摄的 HDR 视频）也能在预览里播放。Glint 自己的七款插件有了更快的新版本，不再需要 Deno，可以在 **插件 → 更新** 里安装。
>
> **1.3.1** 修复了属性窗口以及复制、移动窗口顶部的最小化和关闭按钮没有反应的问题，在侧边栏里点了文件夹之后，`Alt+Enter` 也能打开属性了。安装在 Program Files 里的 Glint 现在可以更新，更新时 Windows 会请求管理员批准。
>
> **1.3.0** 现已发布，大部分内容来自大家在 1.2 之后提出的建议：`Alt+Enter` 在 **Glint 自己的窗口**中显示属性；可以直接在预览中编辑文本（**设置 → 预览**）；右键点文件夹，选 **更多 → 文件夹图标…**，可以给单个文件夹设置自己的图标；右键菜单的项目可以隐藏和调整顺序，也可以让 Windows 菜单先打开；分组可以折叠，网格、照片和分栏视图里也有分组；列可以拖动调换位置，还可以全部保留并横向滚动；文件和文件夹可以显示**占用空间**；地址和工具栏可以放在同一行；Everything 1.5 运行时，可以用它来查找文件名和显示文件夹大小，便携版也可以（**设置 → 即时搜索**）。大部分新选项默认关闭，可以在设置里打开。**主题**也能做到更多：随一天的时间和文件夹的类型变化，并随着滚动而移动，可以在主题库里试试 **Deep Dive**。详见[发行说明](https://github.com/shadijhade/glint/releases/tag/v1.3.0)（英文）。
>
> **1.2** 带来了可以添加文件的压缩包、Glint 自己的复制和删除窗口，以及界面语言的选择（[发行说明](https://github.com/shadijhade/glint/releases/tag/v1.2.0)，英文）。从 1.2 开始，窗口默认是纯色的：如果你喜欢 Mica，请在 **设置 → 外观 → 背景** 里重新选择。
>
> **1.1** 带来了照片视图、自定义快捷键和功能完整的便携版（[发行说明](https://github.com/shadijhade/glint/releases/tag/v1.1.0)，英文）。**如果你从 1.0 或更早的版本升级：** 用 Glint 创建过的带密码的 7z 文件，请用新版本重新创建，旧文件的密码比应有的更容易被猜出；便携版请最后手动更新一次：退出 Glint，把新的 zip 解压到原来的文件夹并覆盖，你的数据会保留。
>
> **1.0** 带来了覆盖整个窗口的**主题**（[118 款](https://shadijhade.github.io/glint-themes/)，也可以只选用其中一部分外观）、**插件市场**（现有 [17 款插件](https://shadijhade.github.io/glint-plugins/)：Git、3D 模型、PDF 页面整理、照片编辑、SFTP/S3、字体预览、主题工坊等），以及在快速预览中整理照片。Glint 的界面共有 12 种语言。

## 为什么用 Glint

-   **文件夹毫秒级打开。** System32 的 5,133 个项目在按下回车 9.4 毫秒后显示完毕，10 万个文件的文件夹只要 53 毫秒。Glint 本身从启动到显示你的文件夹大约五分之一秒。
-   **每个文件夹都显示大小。** 资源管理器把文件夹大小藏在"属性"里，Glint 在打开文件夹时就把它列出来，还能把任何文件夹画成一张占用空间的地图（类似 WizTree）。
-   **任何磁盘上的任何文件，边输入边找到。** 打开"即时搜索"后，一个小服务会像 Everything 那样读取每个 NTFS 磁盘的主文件表，并跟踪之后的每一次变化：在三个磁盘、300 万个文件名里找出所有 `kernel32.dll` 只需 7.7 毫秒。
-   **一个搜索框，同时搜文件名和文件内容。** ripgrep 在同一个搜索框里读取文件内容，PDF、Office 文档和图片里的文字也能搜到。
-   **几乎所有文件都能预览。** 按 `空格` 全尺寸查看：代码、Markdown、PDF、Office 文档、PSD/AI、表格、视频、GIF 动图，以及任何文件的字节；还能在快速预览中直接删除或标注颜色标签。
-   **标签页、双窗格与多文件夹分屏。** 每个窗格有自己的标签页，也可以在单个标签页内并排平铺多个文件夹；两个文件夹可以逐层比较和同步。
-   **主题、插件与时光机。** 118 款主题可改变整个窗口的配色、图标、布局与背景动态效果；内置插件市场扩展更多文件类型与工作流；**时光机**（`Ctrl+Shift+H`）把卷影副本与磁盘更改日志合并到一条时间线上，随时恢复历史版本。
-   **仍然是 Windows。** 耗时较长或需要你确认的复制和移动交由 Windows 自己的文件引擎处理，"替换或跳过"和 UAC 提示都和平时一样，进度则显示在 Glint 自己的窗口里。小操作则由 Glint 直接完成，速度快好几倍：在固态硬盘上复制小文件和文件夹、在同一驱动器内移动文件、删除到回收站。剪贴板、拖放、Windows 右键菜单以及**在打开和保存对话框中使用 Glint**（**设置 → Windows**）都与系统和其它程序无缝衔接。

## 颜色标签、标签和注释

每个文件和文件夹都可以有一个**颜色标签**（一个带名字的颜色，表示状态）、若干**标签**和一段**注释**，用法和 XYplorer 一样（[#8](https://github.com/shadijhade/glint/issues/8)）。

-   **三列。** 颜色标签、标签、注释三列可以显示、隐藏和排序，**分组方式 → 颜色标签** 按颜色标签分组。有颜色标签的行会染上它的颜色，有注释的行带一个小便签图标。
-   **一键操作。** `Alt+1`…`Alt+9` 给选中的项目设置颜色标签，`Alt+0` 取消，`Alt+T` 编辑标签，`Alt+N` 编辑注释。右键菜单里有一排颜色标签的色点，每一步都可以用 `Ctrl+Z` 撤销。
-   **颜色标签由你定义。** 在 **设置 → 颜色标签** 里改名、换颜色、添加和调整顺序，可以直接用中文名。
-   **立刻找到。** `label:重要`、`tag:工作`、`comment:周五`、`has:comment`，`!` 表示"非"。在当前文件夹里边输入边筛选，在即时搜索里同样有效。
-   **不用切换输入法。** 中文输入法打出的全角 `：`、`；`、`，`、`！` 可以直接用在筛选条件里（`label：重要`、`tag：工作，报告`）；标签之间可以用 `，` 或 `、` 分隔；颜色标签还可以用颜色的中文名或英文名来找：`label:红色` 能找到名为 Red 的颜色标签，`label:red` 能找到名为"红色"的颜色标签。
-   **跟着文件走。** 在 NTFS 和 ReFS 上，这些信息保存在文件自身的数据流里，无论用什么程序重命名、移动或复制，它们都不会丢，PowerShell 也能读写。在 exFAT、存储卡和部分 NAS 上，它们保存在文件旁边隐藏的 `.glint-marks` 文件里。详见 [docs/marks.md](docs/marks.md)（英文）。
-   **从 XYplorer 迁移。** 用**导入标记…**读取 XYplorer 的 `tag.dat`，导入前可以先看预览，中文名称原样保留，整个导入可以一次撤销。两个软件同时使用时，Glint 可以持续跟随 XYplorer 的变化，并且只读取、从不改动 XYplorer 的文件；也可以导出成 XYplorer `tagload` 能读取的格式。

## 安装

| 方式 | 说明 |
| :--- | :--- |
| **[Microsoft Store](https://apps.microsoft.com/detail/9NQLRJ3HF1C9)** | 由 Microsoft 签名，安装时没有警告（兼容智能应用控制），由商店保持更新。 |
| **[安装程序](https://github.com/shadijhade/glint/releases/latest/download/Glint-setup.exe)** | 几秒钟装好，不需要管理员权限，自带 ripgrep 和 fd，自动更新。 |
| **winget** | 安装程序版：`winget install shadijhade.Glint`；商店版：`winget install 9NQLRJ3HF1C9 --source msstore` |
| **[Scoop](https://scoop.sh/)** | `scoop bucket add shadijhade https://github.com/shadijhade/scoop-bucket`，然后 `scoop install shadijhade/glint` |
| **[便携版 zip](https://github.com/shadijhade/glint/releases/latest/download/Glint-portable.zip)** | 解压到任意文件夹即可运行 `Glint.exe`，设置与工具都保存在该文件夹中（[详见说明](docs/portable.md)）。 |

需要 64 位的 Windows 10 或 11，不需要 WebView2 或其他运行库。

## 常用快捷键

`F1`（或 `Ctrl+/`）显示全部快捷键，`Ctrl+,` 打开设置。

| 按键 | 作用 |
| :--- | :--- |
| `Enter` · `空格` | 打开（压缩包像文件夹一样打开）· 快速预览 |
| `Ctrl+K` | 命令面板：常用文件夹、路径和所有命令 |
| `Ctrl+F` | 搜索：输入即筛选当前文件夹，`Enter` 搜索子文件夹 |
| `Ctrl+Alt+F` | 在任何程序里呼出，搜索所有磁盘 |
| `Ctrl+T` · `Ctrl+W` · `Ctrl+Shift+T` | 新建标签页 · 关闭 · 恢复刚关闭的 |
| `Ctrl+Shift+D` · `F6` / `Tab` | 双窗格 · 在窗格之间切换 |
| `F2` | 重命名（选中多个时为批量重命名） |
| `F7` · `Ctrl+Shift+S` | 放入新文件夹 · 移动或复制到文件夹 |
| `Ctrl+Z` · `Ctrl+Y` | 撤销上一次复制、移动、重命名、删除或新建 · 重做 |
| `Ctrl+Shift+H` | 时光机：浏览并恢复文件夹的历史版本 |
| `Alt+J` | 跳转模式：为界面元素标上字母，输入即直达 |
| `Alt+1`…`Alt+9` · `Alt+T` · `Alt+N` | 设置颜色标签（`Alt+0` 取消）· 编辑标签 · 编辑注释 |

## 还没有做到的

-   中文文件名目前按字符编码排序，还不是中文版资源管理器的拼音顺序；也还不能用拼音首字母搜索中文文件名。

如果这些对你很重要，或者你遇到了问题，欢迎在 [Issues](https://github.com/shadijhade/glint/issues) 里用中文告诉我。

## 许可

[MIT](LICENSE)
