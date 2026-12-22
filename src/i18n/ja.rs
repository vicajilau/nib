//! Japanese strings.

pub static STRINGS: &[(&str, &str)] = &[
    ("app_title", "Nib Display"),
    ("devices_group_title", "接続済みのデバイス"),
    (
        "no_devices_title",
        "Android/iOS デバイスが接続されていません",
    ),
    (
        "no_devices_subtitle",
        "デバイスを USB ケーブルで接続し、Nib アプリを開いてください",
    ),
    ("conn_usb", "USB"),
    ("conn_wifi", "Wi-Fi"),
    ("conn_wifi_tip", "暗号化と認証を行った Wi-Fi 接続で接続中"),
    ("pair_device", "ペアリング"),
    ("forget_device", "削除"),
    ("forget_title", "{} を削除しますか？"),
    (
        "forget_body",
        "お互いを認識しなくなり、再び使うには改めてペアリングが必要になります。",
    ),
    ("forget_cancel", "キャンセル"),
    ("medium_recommended", "おすすめ"),
    (
        "medium_stop_to_change",
        "接続を変更するには配信を停止してください",
    ),
    (
        "wifi_waiting_pair",
        "ペアリング待ち • 「ペアリング」を押してください",
    ),
    (
        "wifi_offline",
        "ネットワークにありません • デバイスで Nib アプリを開いてください",
    ),
    (
        "pair_code_title",
        "デバイスにこのコードが表示されていますか？",
    ),
    (
        "pair_code_body",
        "デバイスの画面のコードと比べてください。同じ場合のみペアリングしてください。",
    ),
    ("pair_match", "一致します"),
    ("pair_differ", "一致しません"),
    ("pair_done", "デバイスをペアリングしました"),
    ("pair_failed", "ペアリングが完了しませんでした"),
    ("conn_usb_tip", "USB ケーブルで接続中（USB デバッグ不要）"),
    ("gestures_group_title", "タッチとペン"),
    ("row1_title", "タッチスクリーン"),
    (
        "row1_subtitle",
        "GNOME のタッチスクリーンと同じように、タップ、ドラッグ、長押しができます",
    ),
    ("row2_title", "ペン"),
    (
        "row2_subtitle",
        "筆圧や傾きなしの高精度ポインターとして動作します",
    ),
    ("start_stream", "配信を開始"),
    ("stop_stream", "配信を停止"),
    ("device_disconnected", "デバイスが切断されました"),
    (
        "stream_cancelled",
        "ユーザーが配信リクエストをキャンセルしました",
    ),
    ("stream_error", "配信を開始できませんでした"),
    (
        "stream_stopped_externally",
        "システムから配信が停止されました",
    ),
    ("no_free_ports", "別のデバイス用の空きポートがありません"),
    ("tray_show", "メインウィンドウを表示"),
    ("tray_quit", "終了"),
    ("tray_no_devices", "接続されたデバイスはありません"),
    ("tray_streaming_active", "配信中："),
    ("tray_devices_connected", "接続済みのデバイス："),
    ("mode_title", "表示モード"),
    ("speaker_title", "タブレットで音声を再生"),
    (
        "speaker_subtitle",
        "タブレットをサウンド出力に追加します。「設定 → サウンド」で選択してください。",
    ),
    (
        "speaker_failed",
        "タブレットをスピーカーとして設定できませんでした。",
    ),
    ("mode_extend", "拡張"),
    ("mode_mirror", "ミラーリング"),
];
