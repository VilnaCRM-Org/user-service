<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\EventListener;

use App\User\Infrastructure\EventListener\SchemathesisCleanupListener;
use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Contracts\Cache\TagAwareCacheInterface;

final class SchemathesisCleanupListenerEnvironmentGuardTest extends
    SchemathesisCleanupListenerTestCase
{
    /**
     * @return iterable<string, array{string}>
     */
    public static function nonSchemathesisEnvironments(): iterable
    {
        yield 'prod' => ['prod'];
        yield 'dev' => ['dev'];
        yield 'test' => ['test'];
        yield 'load_test' => ['load_test'];
    }

    #[DataProvider('nonSchemathesisEnvironments')]
    public function testListenerDoesNothingOutsideSchemathesisEnvironment(
        string $appEnv
    ): void {
        $cache = $this->createMock(TagAwareCacheInterface::class);
        $cache->expects($this->never())->method('invalidateTags');
        $this->expectations->expectNoRepositoryCalls();

        $request = $this->schemathesisRequest('/api/users/batch', [
            'users' => [['email' => $this->faker->email()]],
        ]);
        $event = $this->terminateEvent($request, Response::HTTP_CREATED);

        $this->createListener($appEnv, $cache)($event);
    }

    public function testEnvironmentConstantIsSchemathesis(): void
    {
        $this->assertSame('schemathesis', SchemathesisCleanupListener::ENVIRONMENT);
    }
}
