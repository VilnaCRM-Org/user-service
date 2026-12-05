<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Shared\Infrastructure\Observability\CompilerPass\SensitiveDataRedactingLoggerPass;
use App\Shared\Kernel;
use App\Tests\Unit\UnitTestCase;
use Monolog\Level;
use Monolog\Logger;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\Yaml\Yaml;

/**
 * Guards that PII redaction is wired through the kernel compiler pass and that production never logs debug.
 */
final class LoggerPiiRedactionWiringTest extends UnitTestCase
{
    public function testKernelRegistersTheRedactingLoggerPassBeforeOptimization(): void
    {
        $container = new ContainerBuilder();
        $build = new \ReflectionMethod(Kernel::class, 'build');
        $build->invoke(new Kernel('test', false), $container);

        $passes = $container->getCompilerPassConfig()->getBeforeOptimizationPasses();

        self::assertCount(1, array_filter(
            $passes,
            static fn (object $pass): bool => $pass instanceof SensitiveDataRedactingLoggerPass
        ));
    }

    public function testDecoratorIsNotAutoregisteredAsAStandaloneService(): void
    {
        $resource = $this->parse('/config/services.yaml')['services']['App\\'];

        self::assertContains(
            '../src/Shared/Infrastructure/Observability/Decorator/SensitiveDataRedactingLogger.php',
            $resource['exclude']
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
