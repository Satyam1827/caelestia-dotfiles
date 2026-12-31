-- Auto power-profile switcher for mpv (managed by my-settings)
-- Reads /sys/class/power_supply/*/online only while mpv is running (zero background daemon).

local mp = require 'mp'
local options = require 'mp.options'
local utils = require 'mp.utils'

local opts = {
    mode = "auto",              -- auto | battery | balanced | quality
    battery_profile = "fast",   -- fast | default | high-quality
    ac_profile = "default",     -- default | high-quality | fast
    ac_deband = false,          -- enable deband when plugged in (auto mode)
    osd = true,                 -- show brief OSD toast on switch
    poll_secs = 3,              -- check interval in seconds while mpv is open
}
options.read_options(opts, "auto_power_profile")

local opts_path = mp.command_native({"expand-path", "~~/script-opts/auto_power_profile.conf"})

local function read_trimmed(path)
    local f = io.open(path, "r")
    if not f then return nil end
    local val = f:read("*l")
    f:close()
    if not val then return nil end
    return (val:gsub("^%s+", ""):gsub("%s+$", ""))
end

local function reload_opts_from_disk()
    if not opts_path or opts_path == "" then return end
    local f = io.open(opts_path, "r")
    if not f then return end
    for line in f:lines() do
        local s = line:match("^%s*(.-)%s*$")
        if s ~= "" and s:sub(1, 1) ~= "#" then
            local k, v = s:match("^([%w_%-]+)%s*=%s*(.-)%s*$")
            if k == "mode" and (v == "auto" or v == "battery" or v == "balanced" or v == "quality") then
                opts.mode = v
            elseif k == "battery_profile" and (v == "fast" or v == "default" or v == "high-quality") then
                opts.battery_profile = v
            elseif k == "ac_profile" and (v == "fast" or v == "default" or v == "high-quality") then
                opts.ac_profile = v
            elseif k == "ac_deband" then
                opts.ac_deband = (v == "yes" or v == "true" or v == "1" or v == "on")
            elseif k == "osd" then
                opts.osd = (v == "yes" or v == "true" or v == "1" or v == "on")
            end
        end
    end
    f:close()
end

-- Discover power supply sysfs paths once at startup so polling does zero dir scans.
local has_battery = false
local ac_online_paths = {}

local function discover_power_supplies()
    local base = "/sys/class/power_supply"
    local entries = utils.readdir(base, "all")
    if not entries then return end
    for _, name in ipairs(entries) do
        if name ~= "." and name ~= ".." then
            local dir = base .. "/" .. name
            local ptype = read_trimmed(dir .. "/type")
            if ptype == "Battery" then
                has_battery = true
            elseif ptype == "Mains" or ptype == "USB" then
                local online_path = dir .. "/online"
                if read_trimmed(online_path) ~= nil then
                    ac_online_paths[#ac_online_paths + 1] = online_path
                end
            end
        end
    end
end

local function is_ac_online()
    if not has_battery or #ac_online_paths == 0 then
        return true
    end
    for _, path in ipairs(ac_online_paths) do
        if read_trimmed(path) == "1" then
            return true
        end
    end
    return false
end

local function apply_rendering_profile(profile_name, enable_deband)
    if profile_name == "fast" then
        mp.set_property("scale", "bilinear")
        mp.set_property("dscale", "bilinear")
        mp.set_property("dither", "no")
        mp.set_property("correct-downscaling", "no")
        mp.set_property("linear-downscaling", "no")
        mp.set_property("sigmoid-upscaling", "no")
        mp.set_property("hdr-compute-peak", "no")
        mp.set_property("allow-delayed-peak-detect", "yes")
        mp.set_property("scale-antiring", "0")
        mp.set_property("hdr-peak-percentile", "0")
        mp.set_property("hdr-contrast-recovery", "0")
        mp.set_property("interpolation", "no")
        mp.set_property("deband", "no")
    elseif profile_name == "high-quality" then
        mp.set_property("scale", "ewa_lanczossharp")
        mp.set_property("dscale", "hermite")
        mp.set_property("dither", "fruit")
        mp.set_property("correct-downscaling", "yes")
        mp.set_property("linear-downscaling", "yes")
        mp.set_property("sigmoid-upscaling", "yes")
        mp.set_property("hdr-compute-peak", "auto")
        mp.set_property("allow-delayed-peak-detect", "no")
        mp.set_property("scale-antiring", "0.6")
        mp.set_property("hdr-peak-percentile", "99.995")
        mp.set_property("hdr-contrast-recovery", "0.30")
        mp.set_property("deband", enable_deband and "yes" or "no")
    else
        -- mpv default profile
        mp.set_property("scale", "lanczos")
        mp.set_property("dscale", "hermite")
        mp.set_property("dither", "fruit")
        mp.set_property("correct-downscaling", "yes")
        mp.set_property("linear-downscaling", "yes")
        mp.set_property("sigmoid-upscaling", "yes")
        mp.set_property("hdr-compute-peak", "auto")
        mp.set_property("allow-delayed-peak-detect", "no")
        mp.set_property("scale-antiring", "0")
        mp.set_property("hdr-peak-percentile", "0")
        mp.set_property("hdr-contrast-recovery", "0")
        mp.set_property("deband", enable_deband and "yes" or "no")
    end
end

local last_key = nil

local function sync_mode(announce)
    local profile_name, deband, label
    local mode = opts.mode

    if mode == "battery" then
        profile_name = "fast"
        deband = false
        label = "Battery saving (fast)"
    elseif mode == "balanced" then
        profile_name = "default"
        deband = false
        label = "Balanced (default)"
    elseif mode == "quality" then
        profile_name = "high-quality"
        deband = true
        label = "Max quality (high-quality + deband)"
    else
        local ac = is_ac_online()
        if ac then
            profile_name = opts.ac_profile
            deband = (profile_name ~= "fast") and opts.ac_deband
            label = "Plugged in (" .. profile_name .. (deband and " + deband" or "") .. ")"
        else
            profile_name = opts.battery_profile
            deband = false
            label = "On battery (" .. profile_name .. ")"
        end
    end

    local key = profile_name .. ":" .. tostring(deband) .. ":" .. label
    if key == last_key then
        return
    end
    last_key = key

    apply_rendering_profile(profile_name, deband)
    mp.msg.info("auto-power-profile: " .. label)
    if announce and opts.osd then
        mp.osd_message("Power mode: " .. label, 2.2)
    end
end

discover_power_supplies()
sync_mode(false)

mp.register_event("file-loaded", function()
    reload_opts_from_disk()
    sync_mode(true)
end)

local interval = tonumber(opts.poll_secs) or 3
if interval < 1 then interval = 1 end
mp.add_periodic_timer(interval, function()
    reload_opts_from_disk()
    sync_mode(true)
end)
