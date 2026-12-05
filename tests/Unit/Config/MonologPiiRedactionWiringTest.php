<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\Yaml\Yaml;

/**
 * Guards that PII redaction is applied to all handlers and that production never logs debug.
 */
final class MonologPiiRedactionWiringTest extends UnitTestCase
{
    public function testRedactionProcessorIsTaggedAsMonologProcessor(): void
    {
        $services = $this->parse('/config/services.yaml')['services'];

        self::assertArrayHasKey(SensitiveDataRedactionProcessor::class, $services);
        self::assertSame(
            ['monolog.processor'],
            $services[SensitiveDataRedactionProcessor::class]['tags']
        );
    }

    public function testProductionStdoutHandlerShipsInfoAndAboveOnly(): void
    {
        $config = $this->parse('/config/packages/monolog.yaml');
        $handler = $config['when@prod']['monolog']['handlers']['stdout_handler'];

        self::assertSame('info', $handler['level']);
        self::assertNotSame('debug', $handler['level']);
    }

    public function testNoHandlerLogsDebugInAnyEnvironment(): void
    {
        $config = $this->parse('/config/packages/monolog.yaml');

        foreach ($config as $environment) {
            $handlers = $environment['handlers'] ?? $environment['monolog']['handlers'] ?? [];
            foreach ($handlers as $handler) {
                self::assertNotSame('debug', $handler['level']);
            }
        }
    }

    /**
     * @return array<string, array<array-key, array|string>>
     */
    private function parse(string $file): array
    {
        return Yaml::parseFile(dirname(__DIR__, 3) . $file, Yaml::PARSE_CUSTOM_TAGS);
    }
}
