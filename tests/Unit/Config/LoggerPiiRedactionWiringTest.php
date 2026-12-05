<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Shared\Infrastructure\Observability\Decorator\SensitiveDataRedactingLogger;
use App\Tests\Unit\UnitTestCase;
use Monolog\Level;
use Monolog\Logger;
use Symfony\Component\Yaml\Yaml;

/**
 * Guards that PII redaction decorates the logger and that production never logs debug.
 */
final class LoggerPiiRedactionWiringTest extends UnitTestCase
{
    public function testRedactingLoggerDecoratesTheLoggerService(): void
    {
        $services = $this->parse('/config/services.yaml')['services'];

        self::assertArrayHasKey(SensitiveDataRedactingLogger::class, $services);
        self::assertSame('logger', $services[SensitiveDataRedactingLogger::class]['decorates']);
        self::assertSame(
            ['@.inner'],
            $services[SensitiveDataRedactingLogger::class]['arguments']
        );
    }

    public function testProductionStdoutHandlerShipsInfoAndAbove(): void
    {
        $handlers = $this->productionHandlers();

        self::assertArrayHasKey('stdout_handler', $handlers);
        self::assertSame(Level::Info, $this->levelOf($handlers['stdout_handler']));
    }

    public function testNoProductionHandlerLogsDebug(): void
    {
        foreach ($this->productionHandlers() as $handler) {
            self::assertNotSame(Level::Debug, $this->levelOf($handler));
        }
    }

    public function testLevelResolutionHandlesCaseNumbersAndMissingLevel(): void
    {
        self::assertSame(Level::Debug, $this->levelOf(['level' => 'DEBUG']));
        self::assertSame(Level::Debug, $this->levelOf(['level' => 100]));
        self::assertSame(Level::Debug, $this->levelOf([]));
        self::assertSame(Level::Info, $this->levelOf(['level' => 'Info']));
    }

    /**
     * @return array<string, array<string, int|string>>
     */
    private function productionHandlers(): array
    {
        $config = $this->parse('/config/packages/monolog.yaml');

        return array_merge(
            $config['monolog']['handlers'],
            $config['when@prod']['monolog']['handlers']
        );
    }

    /**
     * @param array<string, int|string> $handler
     */
    private function levelOf(array $handler): Level
    {
        return Logger::toMonologLevel($handler['level'] ?? 'debug');
    }

    /**
     * @return array<string, array<array-key, array|string>>
     */
    private function parse(string $file): array
    {
        return Yaml::parseFile(dirname(__DIR__, 3) . $file, Yaml::PARSE_CUSTOM_TAGS);
    }
}
