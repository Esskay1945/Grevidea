import 'package:url_launcher/url_launcher.dart';
import 'package:flutter/material.dart';

import '../../core/theme/app_colors.dart';
import '../../core/widgets/grevidea_app_bar.dart';
import '../../core/widgets/feature_directory_drawer.dart';
import '../../state/app_state.dart';

class ClimateGptScreen extends StatefulWidget {
  final AppState appState;

  const ClimateGptScreen({super.key, required this.appState});

  @override
  State<ClimateGptScreen> createState() => _ClimateGptScreenState();
}

class _ClimateGptScreenState extends State<ClimateGptScreen> {
  final _textController = TextEditingController();
  final ScrollController _scrollController = ScrollController();
  bool _isTyping = false;
  bool _web = false;
  bool _papers = false;

  final List<_ChatMessage> _messages = [];

  @override
  void initState() {
    super.initState();
    final ward = widget.appState.baseline.cityWard;
    _messages.addAll([
      _ChatMessage(
        text:
            'Hi ${widget.appState.userName}! Ask me about air quality, recycling or clean travel in $ward. Select Web or Papers to send your question to a search provider for sources.',
        isUser: false,
      ),
    ]);
  }

  final List<String> _promptChips = [
    'What causes air pollution in Thane?',
    'How do I lower commute footprint?',
    'Is TetraPak really recyclable?',
    'Tips to reduce AC energy bill',
  ];

  @override
  void dispose() {
    _textController.dispose();
    _scrollController.dispose();
    super.dispose();
  }

  Future<void> _sendMessage(String text) async {
    final question = text.trim();
    if (_isTyping || question.isEmpty) return;
    setState(() {
      _messages.add(_ChatMessage(text: question, isUser: true));
      _textController.clear();
      _isTyping = true;
    });
    _scrollToBottom();
    try {
      final reply = await widget.appState.api.climateAnswer(
        question,
        web: _web,
        papers: _papers,
      );
      if (!mounted) return;
      _messages.add(_ChatMessage(
        text: reply.text,
        isUser: false,
        links: reply.sources,
        missing: reply.missing,
      ));
    } catch (_) {
      if (mounted) {
        _messages.add(_ChatMessage(
          text: 'The request failed. Please try again.',
          isUser: false,
        ));
      }
    } finally {
      if (mounted) {
        setState(() => _isTyping = false);
        _scrollToBottom();
      }
    }
  }

  Future<void> _openSource(Uri uri) async {
    try {
      if (await launchUrl(uri, mode: LaunchMode.externalApplication)) return;
    } catch (_) {}
    if (mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('Could not open this source.')),
      );
    }
  }

  void _scrollToBottom() {
    Future.delayed(const Duration(milliseconds: 100), () {
      if (_scrollController.hasClients) {
        _scrollController.animateTo(
          _scrollController.position.maxScrollExtent,
          duration: const Duration(milliseconds: 250),
          curve: Curves.easeOut,
        );
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final isDark = Theme.of(context).brightness == Brightness.dark;
    final bg = isDark ? AppColors.darkCanvas : AppColors.lightCanvas;
    final cardBg = isDark ? AppColors.darkSurface : AppColors.lightSurface;
    final textColor =
        isDark ? AppColors.darkTextPrimary : AppColors.inkOf(context);

    return Scaffold(
      backgroundColor: bg,
      drawer: FeatureDirectoryDrawer(appState: widget.appState),
      appBar: GrevideaAppBar(
        title: 'ClimateGPT',
        subtitle:
            'Hyperlocal AI Copilot (${widget.appState.baseline.cityWard})',
        showBack: Navigator.of(context).canPop(),
        appState: widget.appState,
      ),
      body: Column(
        children: [
          // Prompt suggestion chips
          Container(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: Row(
                children: _promptChips.map((chip) {
                  return Padding(
                    padding: const EdgeInsets.only(right: 8),
                    child: ActionChip(
                      label: Text(chip, style: const TextStyle(fontSize: 11)),
                      backgroundColor: cardBg,
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(20),
                        side: BorderSide(
                          color: isDark
                              ? AppColors.darkCardBorder
                              : AppColors.lightCardBorder,
                        ),
                      ),
                      onPressed: _isTyping ? null : () => _sendMessage(chip),
                    ),
                  );
                }).toList(),
              ),
            ),
          ),

          // Message history list
          Expanded(
            child: ListView.builder(
              controller: _scrollController,
              padding: const EdgeInsets.all(16),
              itemCount: _messages.length,
              itemBuilder: (context, index) {
                final msg = _messages[index];
                return Align(
                  alignment:
                      msg.isUser ? Alignment.centerRight : Alignment.centerLeft,
                  child: Container(
                    margin: const EdgeInsets.symmetric(vertical: 4),
                    padding: const EdgeInsets.all(14),
                    constraints: BoxConstraints(
                      maxWidth: MediaQuery.of(context).size.width * 0.8,
                    ),
                    decoration: BoxDecoration(
                      color: msg.isUser ? AppColors.royalForest : cardBg,
                      borderRadius: BorderRadius.circular(18),
                      border: Border.all(
                        color: msg.isUser
                            ? AppColors.accentOf(context).withValues(alpha: 0.3)
                            : (isDark
                                ? AppColors.darkCardBorder
                                : AppColors.lightCardBorder),
                      ),
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        SelectableText(
                          msg.text,
                          style: TextStyle(
                            fontSize: 13,
                            color: msg.isUser
                                ? AppColors.inkOf(context)
                                : textColor,
                            height: 1.4,
                          ),
                        ),
                        if (msg.missing.isNotEmpty)
                          Padding(
                            padding: const EdgeInsets.only(top: 8),
                            child: Text(
                                'No results from ${msg.missing.join(' or ')}.',
                                style: TextStyle(
                                    fontSize: 12,
                                    color: AppColors.mutedOf(context))),
                          ),
                        if (msg.links.isNotEmpty)
                          Wrap(
                            spacing: 6,
                            children: [
                              for (final (i, uri) in msg.links.indexed)
                                ActionChip(
                                  label: Text('${i + 1}. ${uri.host}',
                                      overflow: TextOverflow.ellipsis),
                                  tooltip: uri.toString(),
                                  onPressed: () => _openSource(uri),
                                ),
                            ],
                          ),
                      ],
                    ),
                  ),
                );
              },
            ),
          ),

          if (_isTyping)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 6),
              child: Row(
                children: [
                  SizedBox(
                    width: 14,
                    height: 14,
                    child: CircularProgressIndicator(
                      strokeWidth: 2,
                      color: AppColors.leafOf(context),
                    ),
                  ),
                  SizedBox(width: 8),
                  Text(
                    'ClimateGPT is analyzing...',
                    style: TextStyle(
                      fontSize: 11,
                      color: AppColors.mutedOf(context),
                    ),
                  ),
                ],
              ),
            ),

          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14),
            child: Wrap(spacing: 8, children: [
              FilterChip(
                label: const Text('Web'),
                avatar: const Icon(Icons.public, size: 16),
                selected: _web,
                onSelected: _isTyping ? null : (v) => setState(() => _web = v),
              ),
              FilterChip(
                label: const Text('Papers'),
                avatar: const Icon(Icons.school_outlined, size: 16),
                selected: _papers,
                onSelected:
                    _isTyping ? null : (v) => setState(() => _papers = v),
              ),
            ]),
          ),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            decoration: BoxDecoration(
              color: cardBg,
              border: Border(
                top: BorderSide(
                  color: isDark
                      ? AppColors.darkCardBorder
                      : AppColors.lightCardBorder,
                ),
              ),
            ),
            child: SafeArea(
              child: Row(
                children: [
                  Expanded(
                    child: TextField(
                      controller: _textController,
                      onSubmitted: (t) => _sendMessage(t),
                      decoration: InputDecoration(
                        hintText: 'Ask a climate question…',
                        filled: true,
                        fillColor: isDark
                            ? AppColors.darkSurfaceAlt
                            : AppColors.lightSurfaceAlt,
                        contentPadding: const EdgeInsets.symmetric(
                          horizontal: 16,
                          vertical: 10,
                        ),
                        border: OutlineInputBorder(
                          borderRadius: BorderRadius.circular(24),
                          borderSide: BorderSide.none,
                        ),
                      ),
                    ),
                  ),
                  const SizedBox(width: 6),
                  Container(
                    decoration: const BoxDecoration(
                      color: AppColors.royalForest,
                      shape: BoxShape.circle,
                    ),
                    child: IconButton(
                      icon: const Icon(
                        Icons.send_rounded,
                        color: AppColors.champagneGold,
                        size: 20,
                      ),
                      onPressed: _isTyping
                          ? null
                          : () => _sendMessage(_textController.text),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _ChatMessage {
  final String text;
  final bool isUser;
  final List<Uri> links;
  final List<String> missing;
  _ChatMessage(
      {required this.text,
      required this.isUser,
      this.links = const [],
      this.missing = const []});
}
