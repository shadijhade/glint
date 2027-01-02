//! Simplified Chinese.

use glint_plugin::words::Text::{self, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("从列表中移除")),
    ("Folders with projects", Said("包含项目的文件夹")),
    ("Folder", Said("文件夹")),
    ("Projects", Said("项目")),
    ("Back", Said("返回")),
    ("Add a folder…", Said("添加文件夹…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "你的项目在哪些文件夹中？其下的所有项目都会被找到：每个 Git 仓库，以及每个含有 package.json、Cargo.toml 或 App.csproj 等文件的文件夹。",
        ),
    ),
    ("Pick a folder with projects in it", Said("选择包含项目的文件夹")),
    ("{folder}: {n} files so far", Said("{folder}：目前 {n} 个文件")),
    ("All", Said("全部")),
    ("Not committed", Said("未提交")),
    ("Not pushed", Said("未推送")),
    ("No server", Said("无服务器")),
    ("Name", Said("名称")),
    ("Show", Said("显示")),
    (
        "None of your projects is like this.",
        Said("你的项目中没有符合此条件的。"),
    ),
    (
        "There are no projects in these folders.",
        Said("这些文件夹中没有项目。"),
    ),
    ("Folders…", Said("文件夹…")),
    ("Look again", Said("重新查找")),
    ("Free up space…", Said("释放空间…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Said("{all} 个项目中有 {n} 个含有尚未上传到服务器的工作。"),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said("此电脑上没有 Git，因此无法得知提交情况。可从 git-scm.com 获取"),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said("Git 无法读取其中一些项目。在其文件夹中运行“git status”可查看原因"),
    ),
    ("Project", Said("项目")),
    ("Kind", Said("类型")),
    ("Branch", Said("分支")),
    ("Changes", Said("更改")),
    ("Stashes", Said("储藏")),
    ("To push", Said("待推送")),
    ("To pull", Said("待拉取")),
    ("Last worked on", Said("上次工作时间")),
    ("Can be freed", Said("可释放")),
    ("not in Git", Said("不在 Git 中")),
    ("Git can't read it", Said("Git 无法读取")),
    ("no branch", Said("无分支")),
    ("no server", Said("无服务器")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} 已移到回收站。清空回收站后即可释放空间"),
    ),
    ("Free up space", Said("释放空间")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said("构建结果、软件包和缓存，项目工具会在需要时重新生成它们。"),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("默认勾选一个月内没有人动过的内容。"),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("这里没有项目工具可以重新生成的内容。"),
    ),
    ("Move {size} to the Recycle Bin", Said("将 {size} 移到回收站")),
    ("Folders", Said("文件夹")),
    ("Made by", Said("生成工具")),
    ("Last changed", Said("上次更改")),
    ("Size", Said("大小")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said("此电脑上没有 Git。只有 Git 知道仓库中哪些内容需要保留，因此已跳过这些仓库"),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said("Git 无法读取这些项目，因此已跳过。在其中运行“git status”可查看原因：{paths}"),
    ),
];
