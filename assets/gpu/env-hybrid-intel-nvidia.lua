-- Hybrid graphics (Intel iGPU primary, NVIDIA dGPU on demand via prime-run)
-- Installed automatically only on hybrid Intel + NVIDIA hardware.
hl.env("VK_DRIVER_FILES", "/usr/share/vulkan/icd.d/intel_icd.json")
hl.env("QT_FFMPEG_ENCODING_HW_DEVICE_TYPES", "vaapi")
hl.env("QT_FFMPEG_DECODING_HW_DEVICE_TYPES", "vaapi")
