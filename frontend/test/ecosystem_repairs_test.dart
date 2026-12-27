import 'auth_fixture.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:grevidea/state/app_state.dart';
import 'package:grevidea/core/services/location_service.dart';
import 'package:grevidea/core/theme/app_colors.dart';
import 'package:grevidea/features/dashboard/dashboard_screen.dart';
import 'package:grevidea/features/profile/ecosystem_catalog_screen.dart';
import 'package:flutter/services.dart';

import 'dart:convert';

import 'package:grevidea/main.dart';
import 'package:grevidea/core/widgets/persistent_feature_tray.dart';

void main() async {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => SharedPreferences.setMockInitialValues({}));
  testWidgets(
    'Feature routes keep the tray and preserve form text through dialogs',
    (tester) async {
      final state = AppState(api: AuthFixture());
      await state.signup(
        name: 'Audit',
        email: 'navigation@example.test',
        password: 'testpassword',
      );
      state.completeOnboarding();
      await tester.pumpWidget(GrevideaApp(appState: state));
      final context = tester.element(find.byType(DashboardScreen));
      Navigator.of(context).push(
        MaterialPageRoute(
          builder: (_) =>
              const Scaffold(body: TextField(key: Key('featureInput'))),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.byType(PersistentFeatureTray), findsOneWidget);
      await tester.enterText(
        find.byKey(const Key('featureInput')),
        'preserved destination',
      );
      final featureContext = tester.element(
        find.byKey(const Key('featureInput')),
      );
      showDialog(
        context: featureContext,
        builder: (ctx) => AlertDialog(
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: const Text('Close test dialog'),
            ),
          ],
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await tester.tap(find.text('Close test dialog'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('preserved destination'), findsOneWidget);
      await tester.tap(find.text('Home').last);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.byType(PersistentFeatureTray), findsNothing);
      expect(find.byType(DashboardScreen), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
      state.dispose();
    },
  );
  test('Baseline decimals and multi-modal breakdown survive serialization', () async {
    final baseline = UserBaselineProfile(
      commuteDistances: {'Metro': 12.75, 'Walking': .35},
      dailyCommuteKm: 13.1,
    );
    final restored = UserBaselineProfile.fromJson(baseline.toJson());
    expect(restored.commuteDistances, {'Metro': 12.75, 'Walking': .35});
    expect(restored.dailyCommuteKm, 13.1);
  });
  test('Speed thresholds never infer a car or train without confirmation', () async {
    expect(LocationService.inferMode(6.99), 'walk');
    expect(LocationService.inferMode(7), 'bicycle');
    expect(LocationService.inferMode(25), 'bicycle');
    expect(LocationService.inferMode(25.01), 'unknown_transit');
  });
  test('Onboarding survives restart without awarding unverified points', () async {
    final state = AppState(api: AuthFixture());
    await state.initPersistence();
    await state.signup(
      name: 'Audit',
      email: 'audit@example.test',
      password: 'testpassword',
    );
    state.completeOnboarding();
    final before = state.greenPoints;
    final restored = AppState(api: state.api);
    await restored.initPersistence();
    await restored.login('audit@example.test', 'testpassword');
    expect(restored.hasCompletedOnboarding, isTrue);
    expect(restored.greenPoints, before);
    state.dispose();
    restored.dispose();
  });
  test('Negative reward cost cannot mint points', () async {
    final state = AppState(api: AuthFixture());
    expect(state.redeemReward(cost: -1, rewardName: 'Invalid'), isFalse);
    expect(state.greenPoints, 0);
    state.dispose();
  });
  test(
    'Core text contrast exceeds WCAG AA against light and dark card surfaces',
    () async {
      double contrast(Color text, Color background) {
        final a = text.computeLuminance();
        final b = background.computeLuminance();
        return ((a > b ? a : b) + .05) / ((a > b ? b : a) + .05);
      }

      for (final colors in [
        [AppColors.lightTextPrimary, AppColors.lightSurface],
        [AppColors.lightTextSecondary, AppColors.lightSurfaceAlt],
        [AppColors.darkTextPrimary, AppColors.darkSurface],
        [AppColors.darkTextSecondary, AppColors.darkSurfaceAlt],
      ]) {
        expect(contrast(colors[0], colors[1]), greaterThan(4.5));
      }
    },
  );
  test('The drawer has distinct actions without account or dedicated duplicates', () async {
    final catalog = jsonDecode(
      await rootBundle.loadString('assets/feature_catalog.json'),
    ) as List;
    final tools = catalog.map((f) => f['tool']).toSet();
    expect(tools.length, catalog.length);
    expect(catalog.map((f) => f['group']).toSet(),
        equals(EcosystemFeatureGroups.groups.keys.toSet()));
    for (final entry in catalog) {
      expect(entry['title'], isNotEmpty);
      expect(entry['fields'], isA<List>());
    }
    expect(tools, containsAll(['mission_receipts', 'my_reports', 'compost_coach']));
    for (final duplicate in ['admin_override', 'notification_sender', 'auth_manager',
        'climate_gpt', 'challenge_generator', 'leaderboard']) {
      expect(tools, isNot(contains(duplicate)));
    }
  });
  testWidgets(
    'Home hides analytics; score card opens Tracker and returns to Home',
    (tester) async {
      final state = AppState(api: AuthFixture());
      await tester.pumpWidget(
        MaterialApp(home: DashboardScreen(appState: state)),
      );
      expect(find.text('Your Environmental Score'), findsOneWidget);
      expect(find.text('By Category'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.tap(find.text('Your Environmental Score'));
      await tester.pump();
      expect(find.text('Your Environmental Score'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.tap(find.text('Home').last);
      await tester.pump();
      expect(find.text('Your Environmental Score'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
      state.dispose();
    },
  );
  testWidgets('Full feature directory displays categorized navigation', (
    tester,
  ) async {
    await tester.runAsync(
      () => rootBundle.loadString('assets/feature_catalog.json'),
    );
    final state = AppState(api: AuthFixture());
    await tester.pumpWidget(
      MaterialApp(home: EcosystemCatalogScreen(appState: state)),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 100)),
    );
    await tester.pump();
    expect(find.text('Features'), findsOneWidget);
    await tester.tap(find.text('Climate assistance'));
    await tester.pumpAndSettle();
    expect(find.text('Misinformation Detector'), findsOneWidget);
    await tester.tap(find.text('Misinformation Detector'));
    await tester.pumpAndSettle();
    expect(find.text('Claim'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    state.dispose();
  });
}
