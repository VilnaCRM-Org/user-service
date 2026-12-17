<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Observability\CompilerPass;

use App\Shared\Infrastructure\Observability\Decorator\SensitiveDataRedactingLogger;
use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use Symfony\Component\DependencyInjection\Compiler\CompilerPassInterface;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\Definition;
use Symfony\Component\DependencyInjection\Reference;

final class SensitiveDataRedactingLoggerPass implements CompilerPassInterface
{
    public const DECORATOR_PRIORITY = -1000;

    private const LOGGER_ID_PATTERN =
        '/^monolog\.logger(?:(?!.*\.(?:inner|sensitive_data_redacting)$)\..+)?$/';
    private const INNER_SUFFIX = '.inner';
    private const DECORATOR_SUFFIX = '.sensitive_data_redacting';

    #[\Override]
    public function process(ContainerBuilder $container): void
    {
        $loggers = array_filter(
            $container->getDefinitions(),
            $this->isLogger(...),
            ARRAY_FILTER_USE_BOTH
        );

        foreach (array_keys($loggers) as $id) {
            $this->decorate($container, $id);
        }
    }

    private function isLogger(Definition $definition, string $id): bool
    {
        return !$definition->isAbstract() && preg_match(self::LOGGER_ID_PATTERN, $id) === 1;
    }

    private function decorate(ContainerBuilder $container, string $id): void
    {
        $decoratorId = $id . self::DECORATOR_SUFFIX;

        $container->register($decoratorId, SensitiveDataRedactingLogger::class)
            ->setDecoratedService($id, null, self::DECORATOR_PRIORITY)
            ->setArguments([
                new Reference($decoratorId . self::INNER_SUFFIX),
                new Reference(SensitiveDataRedactionProcessor::class),
            ]);
    }
}
