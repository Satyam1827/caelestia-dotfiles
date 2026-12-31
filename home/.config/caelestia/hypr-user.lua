hl.window_rule({
    name           = "suppress-maximize-events",
    match          = { class = ".*" },
    suppress_event = "maximize",
})

-- Numpad workspace binds (mirrors hyprland/keybinds.lua; keycodes work with NumLock on or off)
local vars = require("variables")
local fn   = require("utils.functions")

local numpad_codes = {
    [1]  = "code:87", -- KP_1 / KP_End
    [2]  = "code:88", -- KP_2 / KP_Down
    [3]  = "code:89", -- KP_3 / KP_Next
    [4]  = "code:83", -- KP_4 / KP_Left
    [5]  = "code:84", -- KP_5 / KP_Begin
    [6]  = "code:85", -- KP_6 / KP_Right
    [7]  = "code:79", -- KP_7 / KP_Home
    [8]  = "code:80", -- KP_8 / KP_Up
    [9]  = "code:81", -- KP_9 / KP_Prior
    [10] = "code:90", -- KP_0 / KP_Insert
}

local function valid_kb(key)
    return type(key) == "string" and key:match("%S") ~= nil
end

for i, code in ipairs(numpad_codes) do
    if valid_kb(vars.kbGoToWs) then
        hl.bind(vars.kbGoToWs .. " + " .. code, fn.wsaction("focus", "", i))
    end
    if valid_kb(vars.kbMoveWinToWs) then
        hl.bind(vars.kbMoveWinToWs .. " + " .. code, fn.wsaction("move", "", i))
    end
    if valid_kb(vars.kbGoToWsGroup) then
        hl.bind(vars.kbGoToWsGroup .. " + " .. code, fn.wsaction("focus", "group", i))
    end
    if valid_kb(vars.kbMoveWinToWsGroup) then
        hl.bind(vars.kbMoveWinToWsGroup .. " + " .. code, fn.wsaction("move", "group", i))
    end
    if valid_kb(vars.kbMoveWinToWsSilent) then
        hl.bind(vars.kbMoveWinToWsSilent .. " + " .. code, fn.wsaction("move_silent", "", i))
    end
end

-- va-wall live wallpaper shortcuts (only bound when va-wall is installed)
local vw = (os.getenv("HOME") or "") .. "/.local/bin/va-wall"
local vw_file = io.open(vw, "r")
if vw_file then
    vw_file:close()
    hl.bind("SUPER + ALT + bracketright",  hl.dsp.exec_cmd(vw .. " ctl next"))
    hl.bind("SUPER + ALT + bracketleft",   hl.dsp.exec_cmd(vw .. " ctl prev"))
    hl.bind("SUPER + ALT + P",             hl.dsp.exec_cmd(vw .. " ctl toggle"))
    hl.bind("SUPER + ALT + W",             hl.dsp.exec_cmd("/usr/bin/kitty --title va-wall -o initial_window_width=105c -o initial_window_height=32c -o remember_window_size=no -e " .. vw .. " cli"))
    hl.bind("SUPER + SHIFT + ALT + Right", hl.dsp.exec_cmd(vw .. " ctl next"))
    hl.bind("SUPER + SHIFT + ALT + Left",  hl.dsp.exec_cmd(vw .. " ctl prev"))
    hl.bind("SUPER + SHIFT + ALT + Space", hl.dsp.exec_cmd(vw .. " ctl toggle"))
end

-- Toggle Caelestia left taskbar in-memory (no shell.json write or config reload!)
hl.bind("SUPER + ALT + B", hl.dsp.exec_cmd("qs -c caelestia ipc call drawers toggle bar"))
