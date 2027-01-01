# The checks. Each one starts from the same state (Reset-App: the arena open, nothing selected, no dialogs) and uses
# real mouse and keyboard input; what it asserts is read back from the accessibility tree and from the disk.
# Dot-sourced by run.ps1 after the libraries. Add one with Add-Check <name> <what it proves> { ... }.

Set-StrictMode -Version 2.0

function Get-ArenaPath { param([string]$Name) return (Join-Path $script:E2E.Arena $Name) }

# A name written in Arabic, from code points (this file stays ASCII).
function New-ArabicName {
    param([string]$Suffix = '.txt')
    return ([string]([char]0x0628) + [char]0x064A + [char]0x062A + [char]0x0627 + $Suffix)   # beh, yeh, teh, alef
}

# Commits the open rename box by clicking away from it (the box commits on losing focus). Enter would commit too, but
# today it also reaches the list's Open (see the rename-enter check), which would launch a file's app.
function Complete-Rename {
    Focus-List
}

# ------------------------------------------------------------------------------------------------ launch

Add-Check 'launch' 'the app starts on the folder it was given, with a named window, tab, address bar and listing' {
    $main = Get-MainWindow
    Assert-True $main 'the main window exists and is called Glint'
    Assert-True (($main.Right - $main.Left) -gt 600) 'the window has a usable size'
    Assert-True (Find-El -Type Group -Name 'Address bar') "the address bar is named 'Address bar'"
    Assert-True (Find-El -Type ToolBar -Name 'Commands') "the command bar is named 'Commands'"
    Assert-True (Find-El -Type Group -Name 'Places') "the sidebar is named 'Places'"
    Assert-Equal (Get-TabTitle) $script:ArenaLeaf 'the tab is called after the folder'
    Assert-Equal (Get-RowNames) (Get-ArenaNames) 'the list shows the folder as the disk has it, folders first'
    $row = Get-Row 'alpha.txt'
    Assert-True ($row.Current.IsEnabled) 'rows are enabled'
}

# ------------------------------------------------------------------------------------------------ keyboard in the list

Add-Check 'keyboard-list' 'arrows, Home, End, type-ahead, Enter on a folder, Backspace, Alt+Up and Ctrl+Backspace work in the list' {
    Select-Row 'alpha.txt'
    Send-Key 'down'
    Assert-Eventually { Test-SelectedIs 'beta.txt' } 'Down moves the selection to beta.txt'
    Send-Key 'down'
    Assert-Eventually { Test-SelectedIs 'dragme.txt' } 'Down again reaches dragme.txt'
    Send-Key 'up'
    Assert-Eventually { Test-SelectedIs 'beta.txt' } 'Up goes back to beta.txt'
    Send-Key 'end'
    $last = (Get-ArenaNames)[-1]
    Assert-Eventually { Test-SelectedIs $last } 'End selects the last row'
    Send-Key 'home'
    Assert-Eventually { Test-SelectedIs 'inbox' } 'Home selects the first row'
    Send-Key 'g'
    Assert-Eventually { Test-SelectedIs 'gamma.md' } 'typing g jumps to gamma.md'

    Send-Key 'home'
    Assert-Eventually { Test-SelectedIs 'inbox' } 'back on inbox'
    Send-Key 'enter'
    Assert-Eventually { (Get-TabTitle) -eq 'inbox' } 'Enter opens the folder (the tab is called inbox)'
    Assert-Eventually { Test-RowNamesAre 'inner.txt' } 'the folder lists its file'
    Send-Key 'backspace'
    Assert-Eventually { (Get-TabTitle) -eq $script:ArenaLeaf } 'Backspace goes back to the arena'
    Assert-Eventually { Test-RowsShown (Get-ArenaNames) } 'the arena lists everything again'

    Select-Row 'inbox'
    Send-Key 'enter'
    Assert-Eventually { (Get-TabTitle) -eq 'inbox' } 'inbox opens again'
    Send-Key 'alt+up'
    Assert-Eventually { (Get-TabTitle) -eq $script:ArenaLeaf } 'Alt+Up goes to the parent folder'
    Assert-Eventually { Test-SelectedIs 'inbox' } 'with the folder left selected'

    Send-Key 'enter'
    Assert-Eventually { (Get-TabTitle) -eq 'inbox' } 'Enter opens the selected folder'
    Send-Key 'ctrl+backspace'
    Assert-Eventually { (Get-TabTitle) -eq $script:ArenaLeaf } 'Ctrl+Backspace goes to the parent folder'
    Assert-Eventually { Test-SelectedIs 'inbox' } 'with the folder left selected'
}

# ------------------------------------------------------------------------------------------------ address bar

Add-Check 'address-bar' 'a path typed into the address bar (Ctrl+L) opens that folder; Ctrl+Backspace deletes a word there; Escape cancels; a crumb goes up' {
    $inbox = Get-ArenaPath 'inbox'
    Open-Path $inbox
    Assert-Eventually { (Get-TabTitle) -eq 'inbox' } 'typing the path of inbox and pressing Enter opens it'
    Assert-Eventually { Test-RowNamesAre 'inner.txt' } 'inbox shows its file'
    Assert-True (-not (Find-El -Type Edit -Name 'Address')) 'the address box closed after Enter'

    Send-Key 'ctrl+l'
    Assert-Eventually { Find-El -Type Edit -Name 'Address' } 'Ctrl+L opens the address box again'
    Send-Text 'C:\this folder does not exist'
    Send-Key 'ctrl+backspace'
    Assert-Eventually { (Get-ElText (Find-El -Type Edit -Name 'Address')) -eq 'C:\this folder does not ' } 'Ctrl+Backspace deletes the last word typed'
    Assert-Equal (Get-TabTitle) 'inbox' 'and goes nowhere'
    Send-Key 'escape'
    Assert-Eventually { -not (Find-El -Type Edit -Name 'Address') } 'Escape closes the address box'
    Assert-Equal (Get-TabTitle) 'inbox' 'Escape left the folder as it was'

    # A crumb of the breadcrumb bar goes up to that folder.
    $crumb = Find-El -Type Button -Name $script:ArenaLeaf
    Assert-True $crumb "the crumb 'arena' is on the bar"
    Invoke-Click $crumb
    Assert-Eventually { (Get-TabTitle) -eq $script:ArenaLeaf } 'clicking the crumb opens the arena'
    Assert-Eventually { Test-RowsShown (Get-ArenaNames) } 'and lists it'

    # The Up button.
    Select-Row 'inbox'
    Send-Key 'enter'
    Assert-Eventually { (Get-TabTitle) -eq 'inbox' } 'into inbox'
    $up = Find-El -Type Button -Name 'Up (Alt+Up)'
    Invoke-Click $up
    Assert-Eventually { (Get-TabTitle) -eq $script:ArenaLeaf } 'the Up button goes to the parent'
}

# ------------------------------------------------------------------------------------------------ menus, rename, undo

Add-Check 'context-menu' 'the folder menu opens on the empty list and New folder runs; Escape closes a menu' {
    $p = Get-EmptyListPoint
    Invoke-ClickAt $p.X $p.Y -Right
    Assert-Eventually { Get-OpenMenu -Name 'Folder menu' } "a right-click on the empty list opens the 'Folder menu'"
    $menu = Get-OpenMenu -Name 'Folder menu'
    $items = Get-Names (Find-Els -Type MenuItem -Root $menu)
    foreach ($want in 'New folder', 'Paste', 'Select all', 'Refresh') {
        Assert-True ($items -contains $want) "the folder menu has '$want' (it has: $($items -join ', '))"
    }
    Send-Key 'escape'
    Assert-Eventually { -not (Get-OpenMenu) } 'Escape closes the menu'

    Invoke-ClickAt $p.X $p.Y -Right
    Assert-Eventually { Get-OpenMenu -Name 'Folder menu' } 'the menu opens again'
    Select-MenuItem -Menu 'Folder menu' -Item 'New folder'
    Assert-Eventually { Get-RenameBox } "New folder puts the new folder's name in the rename box"
    Send-Key 'ctrl+a'
    Send-Text 'e2e-created'
    Complete-Rename
    Assert-Eventually { Test-Path -LiteralPath (Get-ArenaPath 'e2e-created') -PathType Container } 'the folder exists on disk under the typed name'
    Assert-Eventually { (Test-RowsShown @('e2e-created')) -and -not (Get-RenameBox) } 'the list shows it and the rename box is gone'
}

Add-Check 'rename-undo' 'Rename from the item menu opens the real rename box, renames on disk, and Ctrl+Z undoes it' {
    Select-Row 'beta.txt'
    Invoke-Click (Get-Row 'beta.txt') -Right
    Assert-Eventually { Get-OpenMenu -Name 'Item menu' } "a right-click on a row opens the 'Item menu'"
    Select-MenuItem -Menu 'Item menu' -Item 'Rename'
    Assert-Eventually { Get-RenameBox } 'the rename box opens'
    Send-Key 'ctrl+a'
    Send-Text 'renamed.txt'
    Complete-Rename
    Assert-Eventually { (Test-Path -LiteralPath (Get-ArenaPath 'renamed.txt')) -and -not (Test-Path -LiteralPath (Get-ArenaPath 'beta.txt')) } 'the file was renamed on disk'
    Assert-Eventually { (Test-RowsShown @('renamed.txt')) -and (Test-RowGone 'beta.txt') } 'the list shows the new name'

    # The keyboard way, with an Arabic name typed into the box (right to left input).
    $arabic = New-ArabicName
    Select-Row 'moveme.txt'
    Send-Key 'f2'
    Assert-Eventually { Get-RenameBox } 'F2 opens the rename box'
    Send-Key 'ctrl+a'
    Send-Text $arabic
    Complete-Rename
    Assert-Eventually { Test-Path -LiteralPath (Get-ArenaPath $arabic) } 'an Arabic name typed into the rename box reaches the disk intact'
    Assert-Eventually { Test-RowsShown @($arabic) } 'the list shows the Arabic name'

    # Undo the last rename (the Arabic one), then the one before it: two presses of Ctrl+Z.
    Select-Row 'alpha.txt'
    Send-Key 'ctrl+z'
    Assert-Eventually { (Test-Path -LiteralPath (Get-ArenaPath 'moveme.txt')) -and -not (Test-Path -LiteralPath (Get-ArenaPath $arabic)) } 'Ctrl+Z puts moveme.txt back'
    Send-Key 'ctrl+z'
    Assert-Eventually { (Test-Path -LiteralPath (Get-ArenaPath 'beta.txt')) -and -not (Test-Path -LiteralPath (Get-ArenaPath 'renamed.txt')) } 'a second Ctrl+Z puts beta.txt back'
    Assert-Eventually { (Test-RowsShown @('beta.txt', 'moveme.txt')) -and (Test-RowGone 'renamed.txt') } 'the list shows the original names again'
}

Add-Check 'rename-cancel-focus' 'after Escape closes the rename box the keyboard still works (Ctrl+L)' {
    Select-Row 'gamma.md'
    Send-Key 'f2'
    Assert-Eventually { Get-RenameBox } 'F2 opens the rename box'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-RenameBox) } 'Escape closes it'
    Start-Sleep -Milliseconds 400
    Send-Key 'ctrl+l'
    Assert-Eventually { Find-El -Type Edit -Name 'Address' } 'Ctrl+L still opens the address box' 3
}

Add-Check 'rename-enter' 'Enter in the rename box commits the name and does nothing else' {
    Select-Row 'target2'
    Send-Key 'f2'
    Assert-Eventually { Get-RenameBox } 'F2 opens the rename box on a folder (a folder, so a stray Open is harmless)'
    Send-Key 'ctrl+a'
    Send-Text 'e2e-entered'
    Send-Key 'enter'
    Assert-Eventually { Test-Path -LiteralPath (Get-ArenaPath 'e2e-entered') -PathType Container } 'Enter renamed the folder on disk'
    Start-Sleep -Milliseconds 1500
    Assert-Equal (Get-TabTitle) $script:ArenaLeaf 'the tab is still on the arena (Enter must not also open the item)'
}

# ------------------------------------------------------------------------------------------------ the aware menu

Add-Check 'smart-menu' "an archive's menu starts with its head, then Open with Extract here right under it; typing finds a row and Enter runs it" {
    # The arena has no archive: one is made here, and the list shows it by itself (the folder is watched). The next
    # check's reset takes it away again.
    $zip = Get-ArenaPath 'pack.zip'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory((Get-ArenaPath 'inbox'), $zip)
    Assert-Eventually { Test-RowsShown @('pack.zip') } 'the list shows the new archive' 10

    Select-Row 'pack.zip'
    Invoke-Click (Get-Row 'pack.zip') -Right
    Assert-Eventually { Get-OpenMenu -Name 'Item menu' } "a right-click on the archive opens the 'Item menu'"
    $menu = Get-OpenMenu -Name 'Item menu'
    Assert-True (Find-El -Type Group -Name 'pack.zip' -Root $menu) 'the menu starts with a head named after the item'
    $items = @(Get-Names (Find-Els -Type MenuItem -Root $menu))
    # Since 0.16 the menus lead with what is done most: Open, then the archive's own Extract here
    # (after "Open extracted folder" when it was extracted before), and Suggested never repeats a row above.
    $extract = [array]::IndexOf($items, 'Extract here')
    $open = [array]::IndexOf($items, 'Open')
    Assert-True ($open -ge 0 -and $extract -gt $open -and $extract -le $open + 2) "Extract here comes right under Open (items: $($items -join ', '))"

    # Typing in an open menu finds a row anywhere in it; Enter runs the first one found.
    Send-Text 'ren'
    Assert-Eventually { (@(Get-Names (Find-Els -Type MenuItem -Root (Get-OpenMenu -Name 'Item menu'))))[0] -eq 'Rename' } 'typing "ren" leaves the rows that match, Rename first'
    Send-Key 'enter'
    Assert-Eventually { Get-RenameBox } 'Enter runs the row found: the rename box opens on the archive'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-RenameBox) } 'Escape closes the box'
    Assert-True (Test-Path -LiteralPath $zip) 'and the archive keeps its name'
    Focus-List
}

# ------------------------------------------------------------------------------------------------ dragging files

Add-Check 'drag-copy-ctrl' 'a real mouse drag of a file onto a folder row with Ctrl held copies it (the original stays)' {
    $src = Get-ArenaPath 'dragme.txt'
    $before = Get-Content -LiteralPath $src -Raw
    Invoke-Drag (Get-Row 'dragme.txt') (Get-Row 'target') -Ctrl
    Assert-Eventually { Test-Path -LiteralPath (Get-ArenaPath 'target\dragme.txt') } 'the file arrived in target' 8
    Assert-True (Test-Path -LiteralPath $src) 'the original is still where it was (Ctrl copies)'
    Assert-Equal (Get-Content -LiteralPath (Get-ArenaPath 'target\dragme.txt') -Raw) $before 'the copy has the same contents'
    Assert-True (Test-RowsShown @('dragme.txt')) 'the list still shows the original'
}

Add-Check 'drag-move' 'the same drag with no key held moves the file, as both folders are on one drive' {
    $src = Get-ArenaPath 'moveme.txt'
    $before = Get-Content -LiteralPath $src -Raw
    Invoke-Drag (Get-Row 'moveme.txt') (Get-Row 'target2')
    Assert-Eventually { Test-Path -LiteralPath (Get-ArenaPath 'target2\moveme.txt') } 'the file arrived in target2' 8
    Assert-Eventually { -not (Test-Path -LiteralPath $src) } 'and left its folder (a drag on one drive moves)'
    Assert-Equal (Get-Content -LiteralPath (Get-ArenaPath 'target2\moveme.txt') -Raw) $before 'with its contents'
    Assert-Eventually { Test-RowGone 'moveme.txt' } 'the list no longer shows it'
}

# Opens the folder in a File Explorer window in front of Glint, over the lower right of it: the names in Glint's list
# stay visible on the left. Returns $null when the run cannot have one on this PC (the check is then marked skipped).
function Open-ExplorerOverGlint {
    param([string]$Folder)
    $win = Open-ExplorerWindow $Folder
    if (-not $win) {
        Set-Skip 'Windows opened the folder in a tab of an Explorer window that was already open; the run does not touch windows it did not open'
        return $null
    }
    $glint = Get-MainWindow
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    [GlintE2E.Win]::Place($win.Handle, $glint.Left + 520, $glint.Top + 180, [Math]::Min(640, $screen.Right - $glint.Left - 520), 440)
    Start-Sleep -Milliseconds 1000
    [void][GlintE2E.Win]::Focus($win.Handle)
    return $win
}

# Drags the file out of a real File Explorer window onto Glint's 'target' folder row. `$Prep` is what happens in Glint
# just before the Explorer window opens: 'mouse' moves the pointer over Glint's list, as a person reaching for the
# window does; 'key' presses a key in Glint instead. Returns $true when the file arrived in the folder, $false when
# it did not, $null when the run cannot do the drag on this PC (the check is then marked skipped).
function Invoke-ExplorerDrop {
    param([ValidateSet('mouse', 'key')][string]$Prep)
    $source = Join-Path $script:E2E.Scratch 'from-explorer'
    # Made for each drop, which takes it away.
    Set-Content -LiteralPath (Join-Path $source 'fromexplorer.txt') -Value 'dropped from File Explorer' -Encoding UTF8
    Assert-Eventually { Get-Row 'target' } "Glint lists the 'target' folder"
    if ($Prep -eq 'key') { Send-Key 'home'; Start-Sleep -Milliseconds 300 }
    else {
        $p = Get-EmptyListPoint
        [GlintE2E.Win]::MoveTo($p.X, $p.Y); Start-Sleep -Milliseconds 200
        [GlintE2E.Win]::MoveTo($p.X + 30, $p.Y); Start-Sleep -Milliseconds 300
    }
    $win = Open-ExplorerOverGlint $source
    if (-not $win) { return $null }
    $glint = Get-MainWindow
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($win.Handle)
    Assert-Eventually { @(Find-Els -Type ListItem -Name 'fromexplorer*' -Like -Root $root).Count -gt 0 } 'File Explorer lists the file' 10
    $item = @(Find-Els -Type ListItem -Name 'fromexplorer*' -Like -Root $root)[0]
    Assert-Eventually { Get-Row 'target' } "Glint still lists the 'target' folder"
    $a = Get-Point $item -FromStart 55   # the name, not the empty middle of the row: that would start a marquee
    $b = Get-Point (Get-Row 'target') -FromStart 70
    Assert-True ([GlintE2E.Win]::TopWindowAt($b.X, $b.Y) -eq $glint.Handle) 'the drop point is on Glint, not covered by the Explorer window'
    Write-Log ("  dragging from File Explorer at $($a.X),$($a.Y) to Glint's 'target' row at $($b.X),$($b.Y)")
    Invoke-DragPoints -X1 $a.X -Y1 $a.Y -X2 $b.X -Y2 $b.Y -HoldMs 700
    $arrived = Wait-Until -Seconds 6 -Cond { Test-Path -LiteralPath (Get-ArenaPath 'target\fromexplorer.txt') }
    Close-OurExplorer
    return $arrived
}

Add-Check 'drop-from-explorer' 'a file dragged out of a real File Explorer window onto a folder row on its drive is moved in' {
    $arrived = Invoke-ExplorerDrop -Prep mouse
    if ($null -eq $arrived) { return }
    Assert-True $arrived 'the file dropped from File Explorer arrived in the target folder'
    Assert-Equal (Get-Content -LiteralPath (Get-ArenaPath 'target\fromexplorer.txt') -Raw).Trim() 'dropped from File Explorer' 'with its contents'
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $script:E2E.Scratch 'from-explorer\fromexplorer.txt'))) 'and it left the Explorer folder (a drop on one drive moves)'
    Assert-Eventually { (Get-OpenMenu) -eq $null } 'no menu or dialog opened by the drop'
}

Add-Check 'drop-after-key' 'a file dragged in from File Explorer is also accepted after a key was pressed in Glint' {
    $arrived = Invoke-ExplorerDrop -Prep key
    if ($null -eq $arrived) { return }
    Assert-True $arrived 'the file dropped from File Explorer arrived in the target folder'
}

Add-Check 'drag-from-behind' 'a file dragged out of Glint into a File Explorer window that lies over it arrives, and Glint stays behind; a click brings it to the front' {
    $inbox = Join-Path $script:E2E.Scratch 'to-explorer'
    New-Item -ItemType Directory -Force -Path $inbox | Out-Null
    Set-Content -LiteralPath (Join-Path $inbox 'first.txt') -Value 'shows where the list is'
    $win = Open-ExplorerOverGlint $inbox
    if (-not $win) { return }
    $glint = Get-MainWindow
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($win.Handle)
    Assert-Eventually { @(Find-Els -Type ListItem -Name 'first*' -Like -Root $root).Count -gt 0 } 'File Explorer lists the file' 10
    $a = Get-Point (Get-Row 'dragme.txt') -FromStart 70
    $first = Get-Point @(Find-Els -Type ListItem -Name 'first*' -Like -Root $root)[0] -FromStart 55
    $b = @{ X = $first.X; Y = $first.Y + 120 }   # the empty list under it
    $covered = { [GlintE2E.Win]::TopWindowAt($b.X, $b.Y) -eq $win.Handle }
    $under = [GlintE2E.Win]::Rect($glint.Handle)
    Assert-True ($b.X -lt $under[2] -and $b.Y -lt $under[3]) 'Glint lies under the drop point'
    Assert-True ([GlintE2E.Win]::TopWindowAt($a.X, $a.Y) -eq $glint.Handle) "Glint's row is not covered by the Explorer window"
    [GlintE2E.Win]::MoveTo($a.X, $a.Y); Start-Sleep -Milliseconds 150
    [GlintE2E.Win]::ButtonDown($false); Start-Sleep -Milliseconds 400
    $held = & $covered
    [GlintE2E.Win]::ButtonUp($false)
    Assert-True $held 'Glint is still behind while the button is held on the file'
    Assert-Eventually { [GlintE2E.Win]::Foreground() -eq $glint.Handle } 'it comes to the front when the button is let go'
    [void][GlintE2E.Win]::Focus($win.Handle); Start-Sleep -Milliseconds 800   # and the next press is no double click
    Invoke-DragPoints -X1 $a.X -Y1 $a.Y -X2 $b.X -Y2 $b.Y -HoldMs 300
    Assert-Eventually { Test-Path -LiteralPath (Join-Path $inbox 'dragme.txt') } 'the file arrived in the folder of the Explorer window' 8
    Assert-True (& $covered) 'and Glint is still behind that window'
    Close-OurExplorer
}

# ------------------------------------------------------------------------------------------------ Quick Look

Add-Check 'quick-look' 'Space opens Quick Look on the selected file, an arrow moves to the next item, Space closes it' {
    Select-Row 'alpha.txt'
    Send-Key 'space'
    Assert-Eventually { Get-QuickLook } 'Space opens a Quick Look window'
    Assert-Equal (Get-QuickLook).Current.Name 'Quick Look: alpha.txt' 'it is named after the file'
    Assert-Eventually { (Get-ElText (Find-El -Type Edit -Name 'alpha.txt' -Root (Get-QuickLook))) -like '*the needle is in this file*' } 'it shows the text of the file'
    Send-Key 'right'
    Assert-Eventually { (Get-QuickLook) -and (Get-QuickLook).Current.Name -eq 'Quick Look: beta.txt' } 'the right arrow shows the next item in the folder'
    Send-Key 'space'
    Assert-Eventually { -not (Get-QuickLook) } 'Space closes it'
    Assert-Eventually { Test-SelectedIs 'beta.txt' } 'the selection followed to beta.txt'
    Send-Key 'space'
    Assert-Eventually { Get-QuickLook } 'it opens again'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-QuickLook) } 'Escape closes it'
}

# ------------------------------------------------------------------------------------------------ Properties

Add-Check 'properties-buttons' 'Alt+Enter opens Properties in a window of its own, which its first row moves, and the buttons at its end minimize and close' {
    Select-Row 'alpha.txt'
    Send-Key 'alt+enter'
    Assert-Eventually { @(Get-AppWindows | Where-Object { $_.Title -eq 'Properties: alpha.txt' }).Count -eq 1 } 'Alt+Enter opens the properties of alpha.txt'
    $window = @(Get-AppWindows | Where-Object { $_.Title -eq 'Properties: alpha.txt' })[0]
    $h = $window.Handle
    Set-Foreground $window

    $row = [GlintE2E.Win]::FirstRow($h, 4)
    $before = [GlintE2E.Win]::Rect($h)
    Invoke-DragPoints -X1 $row[0] -Y1 $row[1] -X2 ($row[0] - 90) -Y2 ($row[1] + 60) -Inside
    Assert-Eventually { $r = [GlintE2E.Win]::Rect($h); ($before[0] - $r[0]) -gt 60 -and ($r[1] - $before[1]) -gt 40 } 'the window moves along when its first row is dragged'

    $minimize = [GlintE2E.Win]::FirstRow($h, 1)
    Invoke-ClickAt $minimize[0] $minimize[1]
    Assert-Eventually { [GlintE2E.Win]::Minimized($h) } 'the minimize button minimizes it'
    Set-Foreground $window
    Assert-Eventually { -not [GlintE2E.Win]::Minimized($h) } 'and it comes back'

    # The pointer comes to the button from what the window shows, goes back there, and is on the same point again, each time
    # in one move.
    $close = [GlintE2E.Win]::FirstRow($h, 0)
    foreach ($away in 80, 0, 80) {
        [GlintE2E.Win]::MoveTo($close[0] - $away / 2, $close[1] + $away)
        Start-Sleep -Milliseconds 300
    }
    Invoke-ClickAt $close[0] $close[1]
    Assert-Eventually { -not [GlintE2E.Win]::Exists($h) } 'the close button closes it'
    Assert-Eventually { Test-SelectedIs 'alpha.txt' } 'and the list has its selection still'
}

# ------------------------------------------------------------------------------------------------ command bar


Add-Check 'command-bar' 'the command bar buttons work: New folder, Copy and Paste, Rename, Grid and List, palette, View menu' {
    # New folder
    Click-Button 'New folder'
    Assert-Eventually { Get-RenameBox } 'the New folder button opens the rename box on a new folder'
    Send-Key 'ctrl+a'
    Send-Text 'bar-folder'
    Complete-Rename
    Assert-Eventually { Test-Path -LiteralPath (Get-ArenaPath 'bar-folder') -PathType Container } 'the folder exists on disk'

    # Copy and Paste: Windows names the pasted copy "alpha - Copy.txt".
    Select-Row 'alpha.txt'
    Assert-Eventually { (Get-Button 'Copy (Ctrl+C)').Current.IsEnabled } 'Copy is enabled with a file selected'
    Click-Button 'Copy (Ctrl+C)'
    Assert-Eventually { @([GlintE2E.ClipboardBackup]::FilesNow() | Where-Object { $_ -like '*\alpha.txt' }).Count -eq 1 } 'Copy put the file on the real clipboard'
    Wait-ButtonSettled 'Paste (Ctrl+V)'
    Click-Button 'Paste (Ctrl+V)'
    Assert-Eventually { Test-Path -LiteralPath (Get-ArenaPath 'alpha - Copy.txt') } 'Paste made the copy beside the original' 10
    Assert-Eventually { Test-RowsShown @('alpha - Copy.txt') } 'the list shows the copy'

    # Rename opens the box; Escape leaves the name as it was.
    Select-Row 'gamma.md'
    Click-Button 'Rename (F2)*'
    Assert-Eventually { Get-RenameBox } 'the Rename button opens the rename box on the selected file'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-RenameBox) } 'Escape closes the box'
    Assert-True (Test-Path -LiteralPath (Get-ArenaPath 'gamma.md')) 'and the file keeps its name'
    Focus-List   # nothing holds the keyboard now (see rename-cancel-focus), so a person would click into the list

    # Grid and List: the same items, laid out in tiles and then in rows again. (A dock with little room has the views
    # in its View menu.)
    $view = @{ Opens = 'View: *'; Menu = 'View'; Type = 'CheckBox' }
    Invoke-DockCommand -Button 'Grid, with thumbnails*' -Item 'Grid, with thumbnails' @view
    Assert-Eventually { Test-GridLayout } 'the Grid button lays the items out in tiles'
    Assert-True (Test-RowsShown @('alpha.txt', 'target')) 'the same items are there'
    Invoke-DockCommand -Button 'List (Ctrl+Shift+6)' -Item 'List' @view
    Assert-Eventually { -not (Test-GridLayout) } 'the List button puts them in rows again'

    # The command palette: opened from the dock (its button in a wide window, else the Tools menu), runs a command by
    # name.
    Invoke-DockCommand -Button 'Command palette (Ctrl+K)' -Opens 'Tools' -Menu 'Tools' -Item 'Command palette'
    Assert-Eventually { Find-El -Type Group -Name 'Command palette' } 'Command palette in the dock opens the palette'
    Send-Text 'grid'
    Assert-Eventually { Find-El -Type ListItem -Name 'Show as a grid*' -Like } 'typing "grid" finds the grid command'
    Send-Key 'enter'
    Assert-Eventually { (-not (Find-El -Type Group -Name 'Command palette')) -and (Test-GridLayout) } 'Enter runs it: the palette closes and the files are in a grid'
    Invoke-DockCommand -Button 'List (Ctrl+Shift+6)' -Item 'List' @view
    Assert-Eventually { -not (Test-GridLayout) } 'back to the list'

    # The View menu. A dock with room for every button and its word (a window some 2,000 px wide at 100% scale) shows
    # the four switches as buttons instead: either way all four are there.
    Clear-Toasts
    if (Get-Button 'View: *') {
        Click-Button 'View: *'
        Assert-Eventually { Get-OpenMenu -Name 'View' } 'the View button opens its menu'
        $names = Get-Names (Find-Els -Type CheckBox -Root (Get-OpenMenu -Name 'View'))
        foreach ($want in 'Show hidden items', 'Preview pane', 'Dual pane', 'Compare panes') {
            Assert-True ($names -contains $want) "the View menu has '$want'"
        }
        Send-Key 'escape'
        Assert-Eventually { -not (Get-OpenMenu) } 'Escape closes it'
    }
    else {
        foreach ($want in 'Show hidden items*', 'Preview pane*', 'Dual pane*', 'Compare panes*') {
            Assert-True (Get-Button $want) "the bar has the '$want' switch"
        }
    }

    # The Tools menu opens too (its items are tools that may be missing on this PC, so only that it opens is checked).
    Click-Button 'Tools'
    Assert-Eventually { Get-OpenMenu } 'the Tools button opens a menu'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-OpenMenu) } 'Escape closes it'
}

# ------------------------------------------------------------------------------------------------ the zoom

# Turns the wheel with Ctrl held, the pointer on `$El`: a notch at a time (above zero: away from you, the zoom in)
# until `$Until` holds, four at most. One notch is a step of zoom where Windows scrolls three lines a notch, which
# is its default; a PC set to fewer needs more of them.
function Invoke-CtrlWheel {
    param($El, [int]$Direction, [scriptblock]$Until, [int]$FromStart = -1, $Window)
    Set-Foreground $Window
    $pt = Get-Point $El -FromStart $FromStart
    [GlintE2E.Win]::KeyDown([uint16]0x11)
    try {
        for ($i = 0; $i -lt 4; $i++) {
            [GlintE2E.Win]::Wheel($pt.X, $pt.Y, $Direction)
            if (Wait-Until -Seconds 0.25 -Cond $Until) { break }
        }
    }
    finally { [GlintE2E.Win]::KeyUp([uint16]0x11) }
}

Add-Check 'zoom-layout' 'Ctrl and the wheel over a folder change the layout (list, tiles, list) and never open the folder or leave it' {
    # In, over a folder's row: 0.13.0 opened the folder.
    Invoke-CtrlWheel (Get-Row 'inbox') 1 { Test-GridLayout } -FromStart 70
    Assert-Eventually { Test-GridLayout } "a notch in over a folder's row lays the folder out in tiles"
    Assert-Equal (Get-TabTitle) $script:ArenaLeaf 'the folder is the one it was'
    Assert-Equal (Get-RowNames) (Get-ArenaNames) 'with everything it holds, in the same order'
    Start-Sleep -Milliseconds 600   # the wheel's spin ends, and the tiles have landed

    # Out, over the folder's tile at the smallest size: 0.13.0 went to the folder above.
    Invoke-CtrlWheel (Get-Row 'inbox') -1 { -not (Test-GridLayout) }
    Assert-Eventually { -not (Test-GridLayout) } 'a notch out from the smallest tiles is the list again'
    Assert-Equal (Get-TabTitle) $script:ArenaLeaf 'still the same folder'
    Assert-Equal (Get-RowNames) (Get-ArenaNames) 'and the same items'
    Start-Sleep -Milliseconds 600

    # Out again: the list is as far out as the zoom goes.
    Invoke-CtrlWheel (Get-Row 'inbox') -1 { $false } -FromStart 70
    Start-Sleep -Milliseconds 400
    Assert-Equal (Get-TabTitle) $script:ArenaLeaf 'out from the list goes nowhere'
    Assert-True (-not (Test-GridLayout)) 'and the list stays a list'
}

# ------------------------------------------------------------------------------------------------ dual pane, compare

Add-Check 'dual-pane-compare' 'Ctrl+Shift+D shows two panes, F6 switches, Ctrl+Shift+M marks what differs, both toggle off' {
    Send-Key 'ctrl+shift+d'
    Assert-Eventually { @(Get-FileLists).Count -eq 2 } 'Ctrl+Shift+D shows two file lists'
    Assert-True (Find-El -Type Tab -Name 'Left pane tabs') "the left pane's tabs are named"
    Assert-True (Find-El -Type Tab -Name 'Right pane tabs') "the right pane's tabs are named"
    Assert-Equal (Get-RowNames -List 1) (Get-ArenaNames) 'the second pane starts in the same folder'

    # Take the right pane into inbox: click its row, Enter.
    Select-Row 'inbox' -List 1
    Send-Key 'enter'
    Assert-Eventually { Test-RowNamesAre 'inner.txt' -List 1 } 'the right pane shows inbox while the left one stays'
    Assert-True (Test-RowsShown (Get-ArenaNames) -List 0) 'the left pane still shows the arena'

    Send-Key 'ctrl+shift+m'
    Assert-Eventually { Find-El -Type Group -Name 'Only here: alpha.txt' } 'compare panes marks alpha.txt as only in the left pane' 8
    Assert-True (Find-El -Type Group -Name 'Only here: inner.txt') 'and inner.txt as only in the right one'
    Send-Key 'ctrl+shift+m'
    Assert-Eventually { -not (Find-El -Type Group -Name 'Only here: alpha.txt') } 'a second Ctrl+Shift+M takes the marks off'

    Send-Key 'f6'
    Start-Sleep -Milliseconds 300
    Send-Key 'ctrl+shift+d'
    Assert-Eventually { @(Get-FileLists).Count -eq 1 } 'Ctrl+Shift+D closes the second pane'
}

# ------------------------------------------------------------------------------------------------ the one search

Add-Check 'search-inside' 'Ctrl+Shift+F goes to the search box; a word and Enter list the file that holds it, with the line under it; Escape goes back' {
    Send-Key 'ctrl+shift+f'
    Assert-Eventually { Find-El -Type Edit -Name 'Search * and its subfolders.' -Like } 'Ctrl+Shift+F puts the keyboard in the search box'
    Send-Text 'needle'
    Send-Key 'enter'
    Assert-Eventually { Get-SearchBar } 'Enter shows the search results'
    Assert-Eventually { Find-El -Type Group -Name 'Inside files' } 'the results have a part for what was found inside files' 15
    Assert-Eventually { Find-El -Type Button -Name 'Line 2: the needle is in this file' } 'the matching line is listed, with its number' 15
    Assert-True (Get-Row -Name 'alpha.txt') 'under the file it is in, a row like any other'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-SearchBar) } 'Escape in the box leaves the results'
    Assert-Eventually { Test-RowsShown (Get-ArenaNames) } 'and the folder is listed'
}

Add-Check 'search-history' 'a folder opened from search results: Backspace brings the results back with it selected, the mouse''s back button the folder searched, its forward button the results again' {
    Send-Key 'ctrl+f'
    Assert-Eventually { Find-El -Type Edit -Name 'Search * and its subfolders.' -Like } 'Ctrl+F puts the keyboard in the search box'
    # 'inbo', not 'inbox': a tab showing results is called after their words, so the two titles differ.
    Send-Text 'inbo'
    Send-Key 'enter'
    Assert-Eventually { Get-SearchBar } 'Enter shows the search results'
    Assert-Eventually { Get-Row -Name 'inbox' } 'the folder inbox is among them'
    Select-Row 'inbox'
    Send-Key 'enter'
    Assert-Eventually { (Get-TabTitle) -eq 'inbox' -and -not (Get-SearchBar) } 'Enter opens the folder from the results'
    Assert-Eventually { Test-RowNamesAre 'inner.txt' } 'which lists its file'
    Send-Key 'backspace'
    Assert-Eventually { Get-SearchBar } 'Backspace brings the results back'
    Assert-Eventually { (Get-TabTitle) -eq 'inbo' } 'with their words'
    Assert-Eventually { Find-El -Type Edit -Name ('Search ' + $script:ArenaLeaf + ' and its subfolders.') } 'in the folder they were found in'
    Assert-Eventually { Test-SelectedIs 'inbox' } 'with the folder opened from them selected'
    $p = Get-EmptyListPoint
    Invoke-SideButton $p.X $p.Y
    Assert-Eventually { -not (Get-SearchBar) } 'the mouse''s back button leaves the results'
    Assert-Eventually { Test-RowsShown (Get-ArenaNames) } 'for the folder searched, listed whole'
    Invoke-SideButton $p.X $p.Y -Forward
    Assert-Eventually { Get-SearchBar } 'its forward button brings the results back once more'
    Assert-Eventually { Test-SelectedIs 'inbox' } 'inbox still selected'
    Send-Key 'alt+right'
    Assert-Eventually { (Get-TabTitle) -eq 'inbox' -and -not (Get-SearchBar) } 'Alt+Right goes on to the folder opened from them'
    Assert-Eventually { Test-RowNamesAre 'inner.txt' } 'which lists its file again'
}

Add-Check 'escape-minimize' 'Escape clears the search and leaves the keyboard in the box; with nothing to clear, in the box or in the list, it minimizes the window; after F3 with nothing typed it goes back to the list first' {
    $main = (Get-MainWindow).Handle
    Send-Key 'ctrl+f'
    Assert-Eventually { Find-El -Type Edit -Name 'Search * and its subfolders.' -Like } 'Ctrl+F puts the keyboard in the search box'
    foreach ($word in 'alpha', 'beta') {
        Send-Text $word
        Assert-Eventually { Test-RowGone 'gamma.md' } "'$word' typed in the box filters the list"
        Send-Key 'escape'
        Assert-Eventually { Test-RowsShown (Get-ArenaNames) } 'Escape clears it, and the folder is listed'
        Assert-True (-not [GlintE2E.Win]::Minimized($main)) 'with the window still up'
    }
    Send-Key 'escape'
    Assert-Eventually { [GlintE2E.Win]::Minimized($main) } 'Escape with the box empty minimizes the window'
    Set-Foreground

    Select-Row 'alpha.txt'
    Send-Key 'f3'
    Assert-Eventually { Find-El -Type Group -Name 'Search filters' } 'F3 puts the keyboard in the search box, with its hints open'
    Send-Key 'escape'
    Assert-Eventually { -not (Find-El -Type Group -Name 'Search filters') } 'Escape with nothing typed closes them'
    Send-Key 'down'
    Assert-Eventually { Test-SelectedIs 'beta.txt' } 'and the keyboard is in the list again'
    Assert-True (-not [GlintE2E.Win]::Minimized($main)) 'with the window still up'
    Send-Key 'escape'
    Assert-Eventually { @(Get-SelectedNames).Count -eq 0 } 'Escape in the list clears the selection'
    Assert-True (-not [GlintE2E.Win]::Minimized($main)) 'with the window still up'
    Send-Key 'escape'
    Assert-Eventually { [GlintE2E.Win]::Minimized($main) } 'Escape with nothing selected minimizes the window'
    Set-Foreground
}

# ------------------------------------------------------------------------------------------------ marks

# Everything a row says to a screen reader besides its file name: its own name, help text and description, and the
# names of the elements inside it, in one string. The label of an item is spoken in its description ("label Red"),
# as the first run of the marks check found.
function Get-RowSaid {
    param([string]$Name)
    $row = Get-Row -Name $Name
    if (-not $row) { return '' }
    # A row says its kind, size, date and marks in its description ("TXT file, 13 B, Today 9:31 PM, label Red"),
    # which UI Automation keeps as FullDescription: the managed client can't read it, Native.cs asks for it.
    $parts = @($row.Current.Name, $row.Current.HelpText, [GlintE2E.Uia]::Description([System.Windows.Automation.AutomationElement]$row))
    foreach ($e in (Find-Els -Root $row)) { $parts += $e.Current.Name; $parts += $e.Current.HelpText }
    return (($parts | Where-Object { $_ }) -join ' | ')
}

Add-Check 'marks' 'Alt+1 labels the selected file (its row says so), label:red finds it, and the label survives a rename made outside Glint' {
    $first = Get-ArenaPath 'marks-e2e.txt'
    $second = Get-ArenaPath 'marks-e2e-renamed.txt'
    [IO.File]::WriteAllText($first, "marked file`r`n", (New-Object System.Text.UTF8Encoding($false)))
    try {
        Assert-Eventually { Get-Row -Name 'marks-e2e.txt' } 'the new file marks-e2e.txt appears in the list'
        Select-Row 'marks-e2e.txt'
        Send-Key 'alt+1'
        Assert-Eventually { (Get-RowSaid 'marks-e2e.txt') -like '*label Red*' } 'the row of marks-e2e.txt says "label Red" after Alt+1 (a fresh profile has Red first)'
        Assert-True (Test-Path -LiteralPath $first) 'Alt+1 labeled the file and opened nothing, renamed nothing'

        Send-Key 'ctrl+f'
        Assert-Eventually { Find-El -Type Edit -Name 'Search * and its subfolders.' -Like } 'Ctrl+F puts the keyboard in the search box'
        Send-Text 'label:red'
        Send-Key 'enter'
        Assert-Eventually { Get-SearchBar } 'Enter shows the search results for label:red'
        Assert-Eventually { Get-Row -Name 'marks-e2e.txt' } 'label:red finds marks-e2e.txt' 15
        Send-Key 'escape'
        Assert-Eventually { -not (Get-SearchBar) } 'Escape in the box leaves the results'
        Assert-Eventually { Get-Row -Name 'marks-e2e.txt' } 'the folder is listed again'

        # A rename by a program outside Glint: the label is kept in the file, so it comes along.
        & cmd.exe /c ren $first 'marks-e2e-renamed.txt' | Out-Null
        Assert-True (Test-Path -LiteralPath $second) 'ren renamed the file on disk'
        Assert-Eventually { (Get-Row -Name 'marks-e2e-renamed.txt') -and -not (Get-Row -Name 'marks-e2e.txt') } 'the folder watcher shows the new name and drops the old one' 20
        Assert-Eventually { (Get-RowSaid 'marks-e2e-renamed.txt') -like '*label Red*' } 'the row with the new name still says "label Red"' 15
    }
    finally {
        foreach ($f in $first, $second) { if (Test-Path -LiteralPath $f) { Assert-InScratch $f; Remove-Item -LiteralPath $f -Force } }
    }
}

# ------------------------------------------------------------------------------------------------ settings, tabs, sidebar

Add-Check 'settings' 'Ctrl+, opens Settings with its sections; Escape closes it' {
    Send-Key 'ctrl+,'
    Assert-Eventually { Get-SettingsDialog } 'Ctrl+, opens Settings'
    Assert-True (Find-El -Type Tab -Name 'Settings sections') 'it lists its sections'
    $section = Find-El -Type TabItem -Name 'Appearance'
    Assert-True $section "with an 'Appearance' section"
    Invoke-Click $section
    Assert-Eventually { Find-El -Type Group -Name 'Appearance' } 'choosing a section shows its page'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-SettingsDialog) } 'Escape closes Settings'
    Assert-True (Get-FileList) 'and the files are back under it'
}

Add-Check 'custom-menu' "a command made in Settings is in the folder menu and in a folder's own menu, and runs in the folder right-clicked" {
    Send-Key 'ctrl+,'
    Assert-Eventually { Get-SettingsDialog } 'Ctrl+, opens Settings'
    Invoke-Click (Find-El -Type Edit -Name 'Search settings')
    Send-Text 'right-click menu'
    Assert-Eventually { Get-Button 'Right-click menu*Right-click menu' } 'the search in Settings finds the section'
    Click-Button 'Right-click menu*Right-click menu'
    Assert-Eventually { Get-Button 'Add a command' } 'and shows it'
    Click-Button 'Add a command'
    Assert-Eventually { Find-El -Type Edit -Name 'Command' } 'Add a command makes one and opens its boxes'
    # The page scrolls to show all of the boxes, and the button under them with it: it is at rest once they are.
    Wait-ButtonSettled 'Add a command' -StillMs 250 -Seconds 3
    foreach ($box in @('Name', 'Note its name'), @('Command', 'cmd.exe /c echo {name}>noted.txt')) {
        Invoke-Click (Find-El -Type Edit -Name $box[0])
        Send-Key 'ctrl+a'
        Send-Text $box[1]
    }
    Click-Button 'Done'
    Assert-Eventually { -not (Find-El -Type Edit -Name 'Command') } 'Done puts the boxes away'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-SettingsDialog) } 'Escape closes Settings'

    $p = Get-EmptyListPoint
    Invoke-ClickAt $p.X $p.Y -Right
    Assert-Eventually { Get-OpenMenu -Name 'Folder menu' } "a right-click on the empty list opens the 'Folder menu'"
    Assert-True (Find-El -Type MenuItem -Name 'Note its name' -Root (Get-OpenMenu -Name 'Folder menu')) 'the folder menu has the command'
    Send-Key 'escape'
    Assert-Eventually { -not (Get-OpenMenu) } 'Escape closes the menu'

    Invoke-Click (Get-Row 'inbox') -Right
    Select-MenuItem -Menu 'Item menu' -Item 'Note its name'
    $noted = Get-ArenaPath 'inbox\noted.txt'
    Assert-Eventually { (Test-Path -LiteralPath $noted) -and (Get-Content -LiteralPath $noted -Raw) } 'the command wrote its file into the folder right-clicked'
    Assert-Equal (Get-Content -LiteralPath $noted -Raw).Trim() '"inbox"' "and got the folder's name"
    # The console the command ran in (Windows Terminal, when that is where Windows opens them) comes up over Glint and
    # goes again: the next check starts once it has.
    Start-Sleep -Milliseconds 1500
}

Add-Check 'tabs-sidebar' 'Ctrl+T opens a tab, a sidebar place opens in it, Ctrl+W closes it' {
    Send-Key 'ctrl+t'
    Assert-Eventually { @(Find-Els -Type TabItem).Count -eq 2 } 'Ctrl+T adds a tab'
    $docs = Find-El -Type TreeItem -Name 'Documents'
    Assert-True $docs "the sidebar has 'Documents'"
    Invoke-Click $docs
    Assert-Eventually { (Get-TabTitle) -eq 'Documents' } 'clicking a sidebar place opens it in the tab'
    Send-Key 'ctrl+w'
    Assert-Eventually { @(Find-Els -Type TabItem).Count -eq 1 } 'Ctrl+W closes the tab'
    Assert-Eventually { (Get-TabTitle) -eq $script:ArenaLeaf } 'the first tab, still on the arena, is back'
}

# ------------------------------------------------------------------------------------------------ quitting

Add-Check 'quit' 'closing the window quits the app cleanly (exit code 0) and it saves its state' -EndsApp {
    $p = $script:E2E.Process
    $main = Get-MainWindow
    [GlintE2E.Win]::Close($main.Handle)
    if (-not $p.WaitForExit(10000)) {
        # Still running: say whether the window was only hidden (Glint kept running in the tray), is still shown
        # (a question asked before quitting), or closed with the process left behind (quitting hangs), and which
        # windows the process still has. Without this a failure here said nothing about why.
        $after = if (-not [GlintE2E.Win]::Exists($main.Handle)) { 'the window closed but the process stayed' }
                 elseif ([GlintE2E.Win]::Describe($main.Handle).Visible) { 'the window is still shown' }
                 else { 'the window was hidden, as when Glint keeps running in the tray' }
        $windows = @([GlintE2E.Win]::TopWindows($p.Id) | Where-Object { $_.Class -ne 'IME' -and $_.Class -ne 'MSCTFIME UI' } |
            ForEach-Object { '{0} "{1}"{2}' -f $_.Class, $_.Title, $(if ($_.Visible) { '' } else { ' (hidden)' }) }) -join ', '
        throw "the process didn't exit within 10 s of closing the window: $after; its windows: $windows"
    }
    Assert-Equal $p.ExitCode 0 'with exit code 0'
    $state = Get-ProfileFile Roaming 'state.json'
    Assert-True (Test-Path -LiteralPath $state) 'state.json was written on the way out'
    $json = Get-Content -LiteralPath $state -Raw -Encoding UTF8 | ConvertFrom-Json
    Assert-True ($null -ne $json.state.session) 'it holds the session'
}
