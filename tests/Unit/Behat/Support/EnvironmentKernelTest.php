<?php

declare(strict_types=1);

namespace App\Tests\Unit\Behat\Support;

use App\Shared\Application\EventListener\ProductionSecretsConfigurationListener;
use App\Tests\Behat\Support\EnvironmentKernel;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\Definition;
use Symfony\Component\DependencyInjection\ParameterBag\EnvPlaceholderParameterBag;

final class EnvironmentKernelTest extends UnitTestCase
{
    public function testBuildAndCacheDirectoriesAreTheSameIsolatedPath(): void
    {
        $kernel = new EnvironmentKernel(
            'prod',
            false,
            dirname(__DIR__, 4),
            'mongodb://' . $this->faker->domainName()
        );

        self::assertSame($kernel->getCacheDir(), $kernel->getBuildDir());
        self::assertStringContainsString(
            'var/cache/behat-environment/prod',
            $kernel->getCacheDir()
        );
    }

    public function testOnlyMongoTransportOptionsAreOverriddenForBehat(): void
    {
        $testDsn = 'mongodb://' . $this->faker->domainName();
        $expectedDriverOptions = ['context' => ['ssl' => ['verify_peer' => true]]];
        $container = $this->mongoContainer();

        (new EnvironmentKernel('prod', false, dirname(__DIR__, 4), $testDsn))
            ->process($container);

        $arguments = $container
            ->getDefinition('doctrine_mongodb.odm.default_connection')
            ->getArguments();

        self::assertSame($testDsn, $arguments[0]);
        self::assertSame($expectedDriverOptions, $arguments[2]);
        self::assertSame(false, $arguments[1]['tls']);
        self::assertFalse(isset($arguments[1]['tlsCAFile']));
        self::assertFalse($arguments[1]['retryWrites']);
        self::assertSame(1, $container->getEnvCounters()['MONGODB_URL']);
    }

    public function testProductionSecretsGuardReceivesNonDefaultDeploymentValues(): void
    {
        $container = $this->mongoContainer();

        (new EnvironmentKernel('prod', false, dirname(__DIR__, 4), 'mongodb://behat'))
            ->process($container);

        $arguments = $container
            ->getDefinition(ProductionSecretsConfigurationListener::class)
            ->getArguments();

        self::assertMatchesRegularExpression('/^[0-9a-f]{32}$/', $arguments['$appSecret']);
        self::assertMatchesRegularExpression(
            '#^mongodb://behat:[0-9a-f]{32}@behat$#',
            $arguments['$mongodbUrl']
        );
    }

    private function mongoContainer(): ContainerBuilder
    {
        $options = ['tls' => true, 'tlsCAFile' => '/ca.pem', 'retryWrites' => false];
        $driverOptions = ['context' => ['ssl' => ['verify_peer' => true]]];
        $container = new ContainerBuilder(new EnvPlaceholderParameterBag());
        $server = $container->getParameterBag()->resolveValue('%env(MONGODB_URL)%');
        $container->setDefinition(
            'doctrine_mongodb.odm.default_connection',
            new Definition(
                'MongoDB\\Client',
                [$server, $options, $driverOptions]
            )
        );

        $container->setDefinition(
            ProductionSecretsConfigurationListener::class,
            new Definition(ProductionSecretsConfigurationListener::class, [
                '$appEnv' => 'prod',
                '$appSecret' => ProductionSecretsConfigurationListener::COMMITTED_APP_SECRET,
                '$mongodbUrl' => 'mongodb://root:secret@database:27017',
            ])
        );

        return $container;
    }
}
