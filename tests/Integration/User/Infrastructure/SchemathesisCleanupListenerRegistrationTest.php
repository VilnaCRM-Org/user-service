<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Infrastructure;

use App\Tests\Integration\IntegrationTestCase;
use App\User\Infrastructure\EventListener\SchemathesisCleanupListener;
use App\User\Infrastructure\Resolver\SchemathesisCleanupResolver;
use Symfony\Component\EventDispatcher\EventDispatcherInterface;

final class SchemathesisCleanupListenerRegistrationTest extends IntegrationTestCase
{
    public function testListenerIsNotRegisteredOutsideSchemathesisEnvironment(): void
    {
        $environment = self::$kernel->getEnvironment();

        self::assertNotSame(SchemathesisCleanupResolver::ENVIRONMENT, $environment);
        self::assertFalse($this->container->has(SchemathesisCleanupListener::class));
    }

    public function testNoTerminateListenerIsTheCleanupListener(): void
    {
        $dispatcher = $this->container->get('event_dispatcher');
        self::assertInstanceOf(EventDispatcherInterface::class, $dispatcher);

        foreach ($dispatcher->getListeners('kernel.terminate') as $listener) {
            $target = is_array($listener) ? $listener[0] : $listener;
            self::assertNotInstanceOf(SchemathesisCleanupListener::class, $target);
        }
    }
}
