<?php

declare(strict_types=1);

namespace App\Tests\Behat\Support;

use App\Shared\Application\EventListener\ProductionSecretsConfigurationListener;
use LogicException;
use Symfony\Bundle\FrameworkBundle\Kernel\MicroKernelTrait;
use Symfony\Component\DependencyInjection\Compiler\CompilerPassInterface;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\HttpKernel\Kernel as BaseKernel;

final class EnvironmentKernel extends BaseKernel implements CompilerPassInterface
{
    use MicroKernelTrait;

    public function __construct(
        string $environment,
        bool $debug,
        private readonly string $projectDir,
        private readonly string $testMongoServer,
    ) {
        parent::__construct($environment, $debug);
    }

    #[\Override]
    public function getProjectDir(): string
    {
        return $this->projectDir;
    }

    #[\Override]
    public function getCacheDir(): string
    {
        return sprintf(
            '%s/var/cache/behat-environment/%s',
            $this->projectDir,
            $this->environment
        );
    }

    #[\Override]
    public function getBuildDir(): string
    {
        return $this->getCacheDir();
    }

    #[\Override]
    public function process(ContainerBuilder $container): void
    {
        $definition = $container->getDefinition('doctrine_mongodb.odm.default_connection');
        $options = $definition->getArgument(1);

        if (!is_array($options)) {
            throw new LogicException('The MongoDB connection options must be an array.');
        }

        // Keep Symfony's configured env reference accounted for in the dumped container.
        $container->resolveEnvPlaceholders($definition->getArgument(0));
        $definition->replaceArgument(0, $this->testMongoServer);
        $options['tls'] = false;
        unset($options['tlsCAFile']);
        $definition->replaceArgument(1, $options);
        $this->configureDeploymentSecrets($container);
    }

    #[\Override]
    protected function build(ContainerBuilder $container): void
    {
        parent::build($container);
        $container->addCompilerPass($this);
    }

    /**
     * The connection above is swapped for the Behat MongoDB server, so the production secrets
     * guard sees the values a configured deployment would provide instead of the committed
     * defaults that the test server still uses.
     */
    private function configureDeploymentSecrets(ContainerBuilder $container): void
    {
        $listener = $container->getDefinition(ProductionSecretsConfigurationListener::class);
        $listener->replaceArgument('$appSecret', bin2hex(random_bytes(16)));
        $listener->replaceArgument(
            '$mongodbUrl',
            sprintf('mongodb://behat:%s@behat', bin2hex(random_bytes(16)))
        );
    }
}
