# Remote connections

A remote connection is a Windows share, or a whole server with all its shares (a NAS or another PC, over SMB), that Glint signs in to by itself.

## A Windows share (SMB)

**Add a remote connection** (the last row in the sidebar, or in `Ctrl+K`) takes a share's address, a name for it, a user name and a password. Glint signs in to the share with Windows' own SMB client, the one File Explorer uses, and then the share is a folder like any on this PC: at its own path (`\\192.168.1.6\share`), read and write, with copying, moving, renaming, deleting, previews, thumbnails, search and every app's Open. It sits in the sidebar under **Network**, by its name, and its tooltip shows its path; its right-click menu has **Edit the connection…** and **Remove the connection…**.

The address can also be the server alone (`\\192.168.1.6`, or just `192.168.1.6` or its name). The connection then opens on the folders the server shares, unfolds into them in the sidebar, and each opens with the same user name and password. A share with a connection of its own goes by that one. The shares themselves are added, renamed and removed on the server.

The sign-in has no drive letter and no place in File Explorer, and Windows doesn't restore it at the next logon: Glint signs in again the first time it lists, opens or changes something there in a session. The user name is in Glint's settings; the password is in Credential Manager (`Glint/remote/<id>`), where a [portable Glint](portable.md#on-each-pc)'s stays only until you sign out of Windows, unless you have it kept. With neither, Windows signs in as you, or with what it already keeps for that server. A NAS's own account can be written `NAS\name`. Removing the connection signs out of it, and so does changing its user name or password, so the next use signs in as it says now.

### When Windows won't open a share

Glint carries on where Windows' SMB client stops, on every Windows version, without changing Windows' settings. These apply to any `\\server\share` Glint opens, pinned, typed or a connection's:

-   **Sign in right there.** A share that wants a user name and password (one with no connection yet, or whose password Glint keeps no longer works) opens on a page that says so, with **Sign in…**. That's the connection dialog, made for the share or the one it has: saved, the share opens, and Glint signs in by itself from then on. A share that knows your account but doesn't let it in offers **Sign in as someone else…**; a locked, turned-off or expired account is said as such.
-   **A refused password isn't tried again** on every folder Glint opens: Glint waits until the user name or password changes, since a NAS may lock an account after a few wrong ones.
-   **Another account on the same server.** Windows lets a session reach a server with one account at a time, so a share File Explorer (or a mapped drive) already reached as someone else used to open as that account. Windows tells servers apart by the name they're reached by, so Glint now signs in through an address the server's name has (`\\nas\photos` is opened as `\\192.168.1.6\photos`) and opens the share there, as the connection's account. A connection is for its share by any name of its server.
-   **Guests only, or no signing.** A server that lets in guests only (refused by Windows 10 and 11 Pro and Enterprise, and by every edition since Windows 11 24H2), or one that doesn't sign what it sends (required since 24H2), is said as such, with what helps: an account on the server to sign in with, or SMB signing turned on there.
-   **A sleeping NAS.** Once a share has opened, Glint notes its server's address and, on this PC's network, its network card (in `shares.json` in Glint's data folder). When the server later doesn't answer, Glint says so within about a second (a tab, a sidebar row or a path typed in the address bar), rather than after Windows' wait of half a minute or more, offers **Wake** (a Wake-on-LAN packet) and opens the folder as soon as the server answers, checking every few seconds for ten minutes.
