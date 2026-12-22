//! Spanish strings.

pub static STRINGS: &[(&str, &str)] = &[
    ("app_title", "Nib Display"),
    ("devices_group_title", "Dispositivos Conectados"),
    (
        "no_devices_title",
        "No hay dispositivos Android/iOS conectados",
    ),
    (
        "no_devices_subtitle",
        "Conecta el dispositivo con un cable USB y abre la app Nib",
    ),
    ("conn_usb", "USB"),
    ("conn_wifi", "Wi-Fi"),
    (
        "conn_wifi_tip",
        "Conectado por Wi-Fi con una conexión cifrada y autenticada",
    ),
    ("pair_device", "Emparejar"),
    ("forget_device", "Olvidar"),
    ("forget_title", "¿Olvidar {}?"),
    (
        "forget_body",
        "Dejarán de reconocerse y habrá que emparejarlos de nuevo para volver a usarlos.",
    ),
    ("forget_cancel", "Cancelar"),
    ("medium_recommended", "Recomendado"),
    (
        "medium_stop_to_change",
        "Detén la transmisión para cambiar de conexión",
    ),
    (
        "wifi_waiting_pair",
        "Esperando a ser emparejado • Pulsa Emparejar",
    ),
    (
        "wifi_offline",
        "No está en la red • Abre la app Nib en el dispositivo, u olvídalo si ya no existe",
    ),
    ("pair_code_title", "¿La tablet muestra este código?"),
    (
        "pair_code_body",
        "Compara el código con el de la pantalla del dispositivo. Solo empareja si son idénticos.",
    ),
    ("pair_match", "Coinciden"),
    ("pair_differ", "Son distintos"),
    ("pair_done", "Dispositivo emparejado"),
    ("pair_failed", "No se completó el emparejamiento"),
    (
        "conn_usb_tip",
        "Conectado por cable USB, sin depuración USB",
    ),
    ("gestures_group_title", "Táctil y lápiz"),
    ("row1_title", "Pantalla táctil"),
    (
        "row1_subtitle",
        "Toca, arrastra y mantén pulsado como en cualquier pantalla táctil de GNOME",
    ),
    ("row2_title", "Lápiz"),
    (
        "row2_subtitle",
        "Actúa como puntero de precisión, sin presión ni inclinación",
    ),
    ("start_stream", "Iniciar transmisión"),
    ("stop_stream", "Detener transmisión"),
    ("device_disconnected", "Dispositivo desconectado"),
    ("stream_cancelled", "Transmisión cancelada por el usuario"),
    ("stream_error", "Error al iniciar transmisión"),
    (
        "stream_stopped_externally",
        "Transmisión detenida desde el sistema",
    ),
    (
        "no_free_ports",
        "No quedan puertos libres para otro dispositivo",
    ),
    ("tray_show", "Mostrar ventana principal"),
    ("tray_quit", "Salir"),
    ("tray_no_devices", "No hay dispositivos conectados"),
    ("tray_streaming_active", "Transmitiendo a"),
    ("tray_devices_connected", "Dispositivos conectados:"),
    ("mode_title", "Modo de Pantalla"),
    ("speaker_title", "Sonido en el tablet"),
    (
        "speaker_subtitle",
        "Añade el tablet a tus salidas de sonido. Elígelo en Ajustes → Sonido.",
    ),
    (
        "speaker_failed",
        "No se pudo configurar el tablet como altavoz.",
    ),
        ("mic_title", "Tablet como micrófono"),
    ("mic_subtitle", "Añade el tablet a tus entradas de sonido, y solo graba mientras esto esté activado. Elígelo en Ajustes → Sonido."),
    ("mic_failed", "No se pudo configurar el tablet como micrófono."),
    ("mode_extend", "Extender"),
    ("mode_mirror", "Duplicar"),
];
