import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/ui/decoder/active_label.dart';

void main() {
  test('the label opens when the thing turns on and folds after a while', () {
    fakeAsync((async) {
      final label = ActiveLabel(shownFor: const Duration(seconds: 4));
      expect(label.on, isFalse);

      label.follow(true);
      expect(label.on, isTrue);
      async.elapse(const Duration(seconds: 3));
      expect(label.on, isTrue);
      async.elapse(const Duration(seconds: 2));
      expect(label.on, isFalse);
      label.dispose();
    });
  });

  test(
    'telling it again that the thing is still on does not open it again',
    () {
      fakeAsync((async) {
        final label = ActiveLabel(shownFor: const Duration(seconds: 4));
        label.follow(true);
        async.elapse(const Duration(seconds: 5));
        expect(label.on, isFalse);

        label.follow(true);
        expect(label.on, isFalse);
        label.dispose();
      });
    },
  );

  test(
    'the label goes at once when the thing turns off, and opens again when it returns',
    () {
      fakeAsync((async) {
        final label = ActiveLabel();
        label.follow(true);
        expect(label.on, isTrue);
        label.follow(false);
        expect(label.on, isFalse);
        label.follow(true);
        expect(label.on, isTrue);
        label.dispose();
      });
    },
  );
}
