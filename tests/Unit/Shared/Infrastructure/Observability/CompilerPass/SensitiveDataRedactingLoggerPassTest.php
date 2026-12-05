<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Observability\CompilerPass;

use App\Shared\Infrastructure\Observability\CompilerPass\SensitiveDataRedactingLoggerPass;
use App\Shared\Infrastructure\Observability\Decorator\SensitiveDataRedactingLogger;
use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\Definition;
use Symfony\Component\DependencyInjection\Reference;

final class SensitiveDataRedactingLoggerPassTest extends UnitTestCase
{
    public function testDecoratesTheDefaultLoggerAndEveryChannelLogger(): void
    {
        $container = $this->process(['monolog.logger', 'monolog.logger.request']);

        foreach (['monolog.logger', 'monolog.logger.request'] as $id) {
            $definition = $container->getDefinition($id . '.sensitive_data_redacting');

            self::assertSame(SensitiveDataRedactingLogger::class, $definition->getClass());
            self::assertSame([$id, null, -1000], $definition->getDecoratedService());
            self::assertFalse($definition->isPublic());
            self::assertEquals($this->arguments($id), $definition->getArguments());
        }
    }

    public function testUsesThePriorityConstant(): void
    {
        self::assertSame(-1000, SensitiveDataRedactingLoggerPass::DECORATOR_PRIORITY);
    }

    public function testSkipsAbstractDefinitions(): void
    {
        $container = new ContainerBuilder();
        $container->setDefinition('monolog.logger_prototype', $this->abstractDefinition());
        $container->setDefinition('monolog.logger.prototype', $this->abstractDefinition());

        $before = array_keys($container->getDefinitions());

        (new SensitiveDataRedactingLoggerPass())->process($container);

        self::assertSame($before, array_keys($container->getDefinitions()));
    }

    public function testSkipsAliasesUnrelatedAndGeneratedIds(): void
    {
        $container = $this->containerWith([
            'monolog.handler.main',
            'logger_other',
            'monolog.logger_other',
            'monolog.logger.request.inner',
            'monolog.logger.sensitive_data_redacting',
        ]);
        $container->setAlias('monolog.logger.aliased', 'monolog.logger.request');
        $before = array_keys($container->getDefinitions());

        (new SensitiveDataRedactingLoggerPass())->process($container);

        self::assertSame($before, array_keys($container->getDefinitions()));
    }

    /**
     * @param array<int, string> $ids
     */
    private function process(array $ids): ContainerBuilder
    {
        $container = $this->containerWith($ids);
        (new SensitiveDataRedactingLoggerPass())->process($container);

        return $container;
    }

    /**
     * @param array<int, string> $ids
     */
    private function containerWith(array $ids): ContainerBuilder
    {
        $container = new ContainerBuilder();
        foreach ($ids as $id) {
            $container->register($id, \stdClass::class);
        }

        return $container;
    }

    private function abstractDefinition(): Definition
    {
        return (new Definition(\stdClass::class))->setAbstract(true);
    }

    /**
     * @return array<int, Reference>
     */
    private function arguments(string $id): array
    {
        return [
            new Reference($id . '.sensitive_data_redacting.inner'),
            new Reference(SensitiveDataRedactionProcessor::class),
        ];
    }
}
