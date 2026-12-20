use gtk4::glib;

/// Detects whether any of the user's configured system locales is Spanish (`es*`).
pub fn is_spanish() -> bool {
    let languages = glib::language_names();
    for lang in languages {
        if lang.starts_with("es") {
            return true;
        }
    }
    false
}

/// Translates a UI string key into English or Spanish based on the current system locale.
///
/// This is a lightweight alternative to gettext used for in-code UI strings; returns an
/// empty string for unknown keys.
pub fn tr(key: &str) -> &'static str {
    let spanish = is_spanish();
    match key {
        "app_title" => "Nib Display",
        "devices_group_title" => {
            if spanish {
                "Dispositivos Conectados"
            } else {
                "Connected Devices"
            }
        }
        "no_devices_title" => {
            if spanish {
                "No hay dispositivos Android/iOS conectados"
            } else {
                "No Android/iOS devices connected"
            }
        }
        "no_devices_subtitle" => {
            if spanish {
                "Conecta mediante USB-C con Depuración USB habilitada o por Wi-Fi"
            } else {
                "Connect via USB-C with USB Debugging enabled or over Wi-Fi"
            }
        }
        "gestures_group_title" => {
            if spanish {
                "Táctil y lápiz"
            } else {
                "Touch &amp; Stylus"
            }
        }

        "row1_title" => {
            if spanish {
                "Pantalla táctil"
            } else {
                "Touchscreen"
            }
        }
        "row1_subtitle" => {
            if spanish {
                "Toca, arrastra y mantén pulsado como en cualquier pantalla táctil de GNOME"
            } else {
                "Tap, drag and long press as on any GNOME touchscreen"
            }
        }

        "row2_title" => {
            if spanish {
                "Deslizar con 3 dedos"
            } else {
                "3-Finger Swipe"
            }
        }
        "row2_subtitle" => {
            if spanish {
                "Espacios de trabajo y vista general"
            } else {
                "Workspaces and the Activities Overview"
            }
        }

        "row3_title" => {
            if spanish {
                "Lápiz"
            } else {
                "Stylus"
            }
        }
        "row3_subtitle" => {
            if spanish {
                "Actúa como puntero de precisión, sin presión ni inclinación"
            } else {
                "Acts as a precise pointer, without pressure or tilt"
            }
        }

        "start_stream" => {
            if spanish {
                "Iniciar transmisión"
            } else {
                "Start Stream"
            }
        }
        "stop_stream" => {
            if spanish {
                "Detener transmisión"
            } else {
                "Stop Stream"
            }
        }
        "device_disconnected" => {
            if spanish {
                "Dispositivo desconectado"
            } else {
                "Device disconnected"
            }
        }
        "stream_cancelled" => {
            if spanish {
                "Transmisión cancelada por el usuario"
            } else {
                "Stream request cancelled by user"
            }
        }
        "stream_error" => {
            if spanish {
                "Error al iniciar transmisión"
            } else {
                "Failed to start stream"
            }
        }
        "stream_stopped_externally" => {
            if spanish {
                "Transmisión detenida desde el sistema"
            } else {
                "Stream stopped from the system"
            }
        }
        "no_free_ports" => {
            if spanish {
                "No quedan puertos libres para otro dispositivo"
            } else {
                "No free ports left for another device"
            }
        }

        "tray_show" => {
            if spanish {
                "Mostrar ventana principal"
            } else {
                "Show Main Window"
            }
        }
        "tray_quit" => {
            if spanish {
                "Salir"
            } else {
                "Quit"
            }
        }
        "tray_no_devices" => {
            if spanish {
                "No hay dispositivos conectados"
            } else {
                "No devices connected"
            }
        }
        "tray_streaming_active" => {
            if spanish {
                "Transmitiendo a"
            } else {
                "Streaming active to"
            }
        }
        "tray_devices_connected" => {
            if spanish {
                "Dispositivos conectados:"
            } else {
                "Devices connected:"
            }
        }

        "settings_title" => {
            if spanish {
                "Configuración de Pantalla y Transmisión"
            } else {
                "Display and Stream Settings"
            }
        }
        "settings_desc" => {
            if spanish {
                "Configura cómo la tablet muestra el escritorio GNOME"
            } else {
                "Configure how your tablet displays your GNOME desktop"
            }
        }

        "mode_title" => {
            if spanish {
                "Modo de Pantalla"
            } else {
                "Display Mode"
            }
        }
        "mode_subtitle" => {
            if spanish {
                "Extender escritorio como monitor secundario o duplicar pantalla principal"
            } else {
                "Extend desktop as secondary monitor or mirror main screen"
            }
        }
        "mode_extend" => {
            if spanish {
                "Extender escritorio (Monitor secundario)"
            } else {
                "Extend Desktop (Secondary Monitor)"
            }
        }
        "mode_mirror" => {
            if spanish {
                "Duplicar pantalla principal"
            } else {
                "Mirror Main Display"
            }
        }

        "res_title" => {
            if spanish {
                "Resolución"
            } else {
                "Resolution"
            }
        }
        "res_subtitle" => {
            if spanish {
                "Resolución del monitor virtual"
            } else {
                "Virtual monitor resolution"
            }
        }

        "res_native" => {
            if spanish {
                "2560x1600 (Nativa Tablet)"
            } else {
                "2560x1600 (Native Tablet)"
            }
        }

        "fps_title" => {
            if spanish {
                "Tasa de Refresco (FPS)"
            } else {
                "Framerate"
            }
        }
        "fps_subtitle" => {
            if spanish {
                "Tasa de refresco objetivo de la transmisión"
            } else {
                "Target stream refresh rate"
            }
        }
        "fps_60" => {
            if spanish {
                "60 FPS (Fluido)"
            } else {
                "60 FPS (Smooth)"
            }
        }
        "fps_120" => {
            if spanish {
                "120 FPS (Ultra Fluido)"
            } else {
                "120 FPS (Ultra Smooth)"
            }
        }
        "fps_30" => {
            if spanish {
                "30 FPS (Ahorro de energía)"
            } else {
                "30 FPS (Power Saver)"
            }
        }

        _ => "",
    }
}
