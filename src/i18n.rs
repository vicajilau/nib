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
                "Conecta el dispositivo con un cable USB y abre la app Nib"
            } else {
                "Connect the device with a USB cable and open the Nib app"
            }
        }
        "conn_usb" => "USB",
        "conn_adb_usb" => "USB (ADB)",
        "conn_adb_wifi" => "Wi-Fi (ADB)",
        "conn_wifi" => "Wi-Fi",
        "conn_wifi_tip" => {
            if spanish {
                "Conectado por Wi-Fi con una conexión cifrada y autenticada"
            } else {
                "Connected over Wi-Fi with an encrypted, authenticated connection"
            }
        }
        "pair_device" => {
            if spanish {
                "Emparejar"
            } else {
                "Pair"
            }
        }
        "forget_device" => {
            if spanish {
                "Olvidar"
            } else {
                "Forget"
            }
        }
        "forget_title" => {
            if spanish {
                "¿Olvidar {}?"
            } else {
                "Forget {}?"
            }
        }
        "forget_body" => {
            if spanish {
                "Dejarán de reconocerse y habrá que emparejarlos de nuevo para volver a usarlos."
            } else {
                "They will stop recognising each other and will need to be paired again to be used."
            }
        }
        "forget_cancel" => {
            if spanish {
                "Cancelar"
            } else {
                "Cancel"
            }
        }
        "medium_recommended" => {
            if spanish {
                "Recomendado"
            } else {
                "Recommended"
            }
        }
        "wifi_waiting_pair" => {
            if spanish {
                "Esperando a ser emparejado • Pulsa Emparejar"
            } else {
                "Waiting to be paired • Press Pair"
            }
        }
        "wifi_offline" => {
            if spanish {
                "No está en la red • Abre la app Nib en el dispositivo"
            } else {
                "Not on the network • Open the Nib app on the device"
            }
        }
        "pair_code_title" => {
            if spanish {
                "¿La tablet muestra este código?"
            } else {
                "Does the device show this code?"
            }
        }
        "pair_code_body" => {
            if spanish {
                "Compara el código con el de la pantalla del dispositivo. Solo empareja si son idénticos."
            } else {
                "Compare it with the code on the device's screen. Pair only if they are identical."
            }
        }
        "pair_match" => {
            if spanish {
                "Coinciden"
            } else {
                "They match"
            }
        }
        "pair_differ" => {
            if spanish {
                "Son distintos"
            } else {
                "They're different"
            }
        }
        "pair_done" => {
            if spanish {
                "Dispositivo emparejado"
            } else {
                "Device paired"
            }
        }
        "pair_failed" => {
            if spanish {
                "No se completó el emparejamiento"
            } else {
                "Pairing was not completed"
            }
        }
        "conn_usb_tip" => {
            if spanish {
                "Conectado por cable USB, sin depuración USB"
            } else {
                "Connected over the USB cable, without USB debugging"
            }
        }
        "conn_adb_usb_tip" => {
            if spanish {
                "Conectado por cable USB mediante ADB, con la depuración USB activada"
            } else {
                "Connected over the USB cable through ADB, with USB debugging on"
            }
        }
        "conn_adb_wifi_tip" => {
            if spanish {
                "Conectado por Wi-Fi mediante ADB"
            } else {
                "Connected over Wi-Fi through ADB"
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
                "Lápiz"
            } else {
                "Stylus"
            }
        }
        "row2_subtitle" => {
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

        "mode_title" => {
            if spanish {
                "Modo de Pantalla"
            } else {
                "Display Mode"
            }
        }
        "mode_extend" => {
            if spanish {
                "Extender"
            } else {
                "Extend"
            }
        }
        "mode_mirror" => {
            if spanish {
                "Duplicar"
            } else {
                "Mirror"
            }
        }

        _ => "",
    }
}
