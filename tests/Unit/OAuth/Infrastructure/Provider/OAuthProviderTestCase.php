<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Provider;

use App\OAuth\Domain\Exception\OAuthProviderException;
use App\Tests\Unit\UnitTestCase;

abstract class OAuthProviderTestCase extends UnitTestCase
{
    protected function assertWrapsFailure(
        string $provider,
        \Throwable $failure,
        callable $call,
    ): void {
        try {
            $call();
            $this->fail('Expected OAuthProviderException.');
        } catch (OAuthProviderException $e) {
            $this->assertSame(
                sprintf('OAuth provider %s error: %s', $provider, $failure->getMessage()),
                $e->getMessage()
            );
            $this->assertSame($failure, $e->getPrevious());
        }
    }
}
