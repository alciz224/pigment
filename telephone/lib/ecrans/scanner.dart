import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import '../composants.dart';

/// L'appareil photo, le temps de lire l'image de l'école. Rend son contenu.
class Scanner extends StatefulWidget {
  const Scanner({super.key});

  @override
  State<Scanner> createState() => _ScannerState();
}

class _ScannerState extends State<Scanner> {
  final _photo = MobileScannerController(formats: const [BarcodeFormat.qrCode]);
  bool _lu = false;

  @override
  void dispose() {
    _photo.dispose();
    super.dispose();
  }

  void _voir(BarcodeCapture vu) {
    final texte = vu.barcodes.firstOrNull?.rawValue;
    if (_lu || texte == null) return;
    _lu = true;
    Navigator.of(context).pop(texte);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text("Scanner l'image")),
    body: Column(
      children: [
        Expanded(
          child: MobileScanner(
            controller: _photo,
            onDetect: _voir,
            placeholderBuilder: (_) => const Center(child: CircularProgressIndicator()),
            errorBuilder: (_, e) => Center(
              child: Vide(
                LucideIcons.cameraOff,
                e.errorCode == MobileScannerErrorCode.permissionDenied
                    ? "L'application n'a pas le droit d'utiliser l'appareil photo. L'autoriser dans les "
                          'réglages du téléphone, ou taper le code.'
                    : "L'appareil photo ne répond pas. Taper le code.",
                action: 'Revenir',
                geste: () => Navigator.of(context).pop(),
              ),
            ),
          ),
        ),
        const SafeArea(
          top: false,
          child: Padding(
            padding: EdgeInsets.all(18),
            child: Text(
              "Placer l'image affichée sur l'ordinateur au milieu de l'écran.",
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: 16, height: 1.4),
            ),
          ),
        ),
      ],
    ),
  );
}
