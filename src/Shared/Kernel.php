<?php

declare(strict_types=1);

namespace App\Shared;

use App\Shared\Infrastructure\Observability\CompilerPass\SensitiveDataRedactingLoggerPass;
use Symfony\Bundle\FrameworkBundle\Kernel\MicroKernelTrait;
use Symfony\Component\DependencyInjection\Compiler\PassConfig;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\HttpKernel\Kernel as BaseKernel;

final class Kernel extends BaseKernel
{
    use MicroKernelTrait;

    #[\Override]
    protected function build(ContainerBuilder $container): void
    {
        $container->addCompilerPass(
            new SensitiveDataRedactingLoggerPass(),
            PassConfig::TYPE_BEFORE_OPTIMIZATION,
            -32
        );
    }
}
