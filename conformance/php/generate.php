<?php

// Runs every case in ../cases through fedeisas/laravel-mail-css-inliner 6.0.0 and writes
// ../fixtures/<group>.json plus ../fixtures/manifest.json with full provenance.

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Fedeisas\LaravelMailCssInliner\CssInlinerPlugin;
use Illuminate\Mail\Events\MessageSending;
use Symfony\Component\Mailer\Envelope;
use Symfony\Component\Mailer\Event\MessageEvent;
use Symfony\Component\Mime\Address;
use Symfony\Component\Mime\Email;
use Symfony\Component\Mime\Part\AbstractMultipartPart;
use Symfony\Component\Mime\Part\AbstractPart;
use Symfony\Component\Mime\Part\TextPart;

$casesDir = dirname(__DIR__) . '/cases';
$outDir = dirname(__DIR__) . '/fixtures';
@mkdir($outDir, 0o755, true);

// Run with working directory set to conformance/cases so relative stylesheet hrefs resolve deterministically.
chdir($casesDir);

$installed = json_decode((string) file_get_contents(__DIR__ . '/vendor/composer/installed.json'), true, flags: JSON_THROW_ON_ERROR);
$versions = [];
foreach ($installed['packages'] ?? $installed as $package) {
    $versions[$package['name']] = $package['version'];
}
ksort($versions);

$provenance = [
    'generator' => 'conformance/php/generate.php',
    'php' => PHP_VERSION,
    'packages' => $versions,
];

$caseFiles = glob($casesDir . '/*.json') ?: [];
sort($caseFiles);

$totalCases = 0;
$filesSummary = [];

foreach ($caseFiles as $file) {
    $group = basename($file, '.json');
    $decoded = json_decode((string) file_get_contents($file), true, flags: JSON_THROW_ON_ERROR);
    $outCases = [];

    foreach ($decoded['cases'] as $case) {
        $outCases[] = runCase($case, $casesDir);
        $totalCases++;
    }

    $fixture = [
        'generated_by' => $provenance,
        'group' => $group,
        'cases' => $outCases,
    ];

    $outPath = "$outDir/$group.json";
    file_put_contents(
        $outPath,
        json_encode($fixture, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE) . "\n"
    );
    $filesSummary["$group.json"] = count($outCases);
}

$manifest = [
    'format_version' => 1,
    'generator' => $provenance['generator'],
    'php' => $provenance['php'],
    'packages' => $provenance['packages'],
    'cases' => $totalCases,
    'files' => $filesSummary,
];

file_put_contents(
    "$outDir/manifest.json",
    json_encode($manifest, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE) . "\n"
);

/**
 * @param array<string, mixed> $case
 * @return array<string, mixed>
 */
function runCase(array $case, string $casesDir): array
{
    $cssFilePaths = $case['css_files'] ?? [];
    $linkedFilePaths = $case['linked_files'] ?? [];
    $html = $case['html'] ?? null;
    $text = $case['text'] ?? null;
    $attachments = $case['attachments'] ?? [];
    $entry = $case['entry'] ?? 'message_sending';

    $cssFilesIn = [];
    $resolvedCssPaths = [];
    foreach ($cssFilePaths as $relPath) {
        $fullPath = $casesDir . '/' . $relPath;
        $content = file_get_contents($fullPath);
        if ($content === false) {
            throw new RuntimeException("Could not read CSS file: $fullPath");
        }
        $cssFilesIn[] = ['path' => $relPath, 'content' => $content];
        $resolvedCssPaths[] = $fullPath;
    }

    $linkedFilesIn = [];
    foreach ($linkedFilePaths as $relPath) {
        $fullPath = $casesDir . '/' . $relPath;
        $content = file_get_contents($fullPath);
        if ($content === false) {
            throw new RuntimeException("Could not read linked CSS file: $fullPath");
        }
        $linkedFilesIn[$relPath] = $content;
    }
    ksort($linkedFilesIn);

    $email = (new Email())
        ->from('sender@example.test')
        ->to('recipient@example.test')
        ->subject('Conformance Test');

    if ($html !== null && $html !== '') {
        $email->html($html);
    } elseif ($html === '') {
        $email->setBody(new TextPart('', 'utf-8', 'html'));
    }
    if ($text !== null) {
        $email->text($text);
    }
    foreach ($attachments as $att) {
        $email->attach($att['body'], $att['filename'], $att['content_type']);
    }

    $plugin = new CssInlinerPlugin($resolvedCssPaths);
    $throws = null;

    try {
        if ($entry === 'symfony_event') {
            $envelope = new Envelope(
                new Address('sender@example.test'),
                [new Address('recipient@example.test')]
            );
            $event = new MessageEvent($email, $envelope, 'null');
            $plugin->handleSymfonyEvent($event);
            $processed = $event->getMessage();
            if (!$processed instanceof Email) {
                throw new RuntimeException('Expected Symfony Email instance after handleSymfonyEvent');
            }
            $email = $processed;
        } else {
            $event = new MessageSending($email);
            $plugin->handle($event);
        }
    } catch (Throwable $e) {
        $throws = [
            'class' => get_class($e),
            'message' => $e->getMessage(),
        ];
    }

    $outHtml = null;
    $outText = null;
    $outAttachments = [];
    $domInfo = null;

    if ($throws === null) {
        $outHtml = extractTextSubtype($email->getBody(), 'html');
        if ($outHtml === null && $email->getHtmlBody() !== null) {
            $outHtml = (string) $email->getHtmlBody();
        }
        $outText = extractTextSubtype($email->getBody(), 'plain');

        foreach ($email->getAttachments() as $part) {
            $outAttachments[] = [
                'filename' => $part->getFilename(),
                'body' => $part->getBody(),
            ];
        }

        $domInfo = $outHtml !== null ? inspectHtml($outHtml) : null;
    }

    return [
        'id' => $case['id'],
        'in' => [
            'entry' => $entry,
            'html' => $html,
            'text' => $text,
            'css_files' => $cssFilesIn,
            'linked_files' => (object) $linkedFilesIn,
            'attachments' => $attachments,
        ],
        'out' => [
            'html' => $outHtml,
            'text' => $outText,
            'attachments' => $outAttachments,
            'dom' => $domInfo,
            'throws' => $throws,
        ],
    ];
}

function extractTextSubtype(?AbstractPart $part, string $subtype): ?string
{
    if ($part === null) {
        return null;
    }
    if ($part instanceof TextPart && $part->getMediaType() === 'text' && $part->getMediaSubtype() === $subtype) {
        return $part->getBody();
    }
    if ($part instanceof AbstractMultipartPart) {
        foreach ($part->getParts() as $child) {
            $found = extractTextSubtype($child, $subtype);
            if ($found !== null) {
                return $found;
            }
        }
    }
    return null;
}

/**
 * Extract structured DOM facts from PHP's HTML output so both Rust and Go ports can
 * assert exact inlined declarations, preserved <style> blocks, and kept/stripped <link> tags.
 *
 * @return array<string, mixed>
 */
function inspectHtml(string $html): array
{
    if (trim($html) === '') {
        return [
            'styled_elements' => [],
            'style_tag_count' => 0,
            'remaining_links' => [],
        ];
    }

    $doc = new DOMDocument();
    $prev = libxml_use_internal_errors(true);
    $doc->loadHTML('<?xml encoding="utf-8" ?>' . $html);
    libxml_clear_errors();
    libxml_use_internal_errors($prev);

    $styledElements = [];
    $styleTagCount = 0;
    $remainingLinks = [];

    $xpath = new DOMXPath($doc);
    foreach ($xpath->query('//*') ?: [] as $node) {
        if (!$node instanceof DOMElement) {
            continue;
        }
        $tag = strtolower($node->tagName);
        if ($tag === 'style') {
            $styleTagCount++;
        }
        if ($tag === 'link') {
            $linkInfo = [];
            foreach (['rel', 'type', 'href', 'itemprop'] as $attr) {
                if ($node->hasAttribute($attr)) {
                    $linkInfo[$attr] = $node->getAttribute($attr);
                }
            }
            $remainingLinks[] = $linkInfo;
        }
        if ($node->hasAttribute('style')) {
            $rawStyle = $node->getAttribute('style');
            $decls = parseStyleDeclarations($rawStyle);
            $styledElements[] = [
                'tag' => $tag,
                'id' => $node->hasAttribute('id') ? $node->getAttribute('id') : null,
                'class' => $node->hasAttribute('class') ? $node->getAttribute('class') : null,
                'raw_style' => $rawStyle,
                'declarations' => $decls,
            ];
        }
    }

    return [
        'styled_elements' => $styledElements,
        'style_tag_count' => $styleTagCount,
        'remaining_links' => $remainingLinks,
    ];
}

/**
 * @return array<string, string>
 */
function parseStyleDeclarations(string $style): array
{
    $decls = [];
    foreach (explode(';', $style) as $part) {
        $part = trim($part);
        if ($part === '') {
            continue;
        }
        $pos = strpos($part, ':');
        if ($pos === false) {
            continue;
        }
        $prop = strtolower(trim(substr($part, 0, $pos)));
        $val = preg_replace('/\s+/', ' ', trim(substr($part, $pos + 1))) ?? trim(substr($part, $pos + 1));
        $decls[$prop] = $val;
    }
    ksort($decls);
    return $decls;
}
