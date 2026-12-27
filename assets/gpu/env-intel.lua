-- Intel iGPU hardware video acceleration hints for Qt FFmpeg.
-- Installed automatically on Intel-only systems without a dedicated NVIDIA GPU.
hl.env("QT_FFMPEG_ENCODING_HW_DEVICE_TYPES", "vaapi")
hl.env("QT_FFMPEG_DECODING_HW_DEVICE_TYPES", "vaapi")
