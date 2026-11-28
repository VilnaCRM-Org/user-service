<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Infrastructure\Adapter\ConfiguredAvatarUrlResolver;

final class ConfiguredAvatarUrlResolverTest extends UnitTestCase
{
    public function testAppendsTheKeyToTheBaseUrl(): void
    {
        $resolver = new ConfiguredAvatarUrlResolver('https://cdn.example.test/avatars');

        $this->assertSame(
            'https://cdn.example.test/avatars/k.webp',
            $resolver->resolve('k.webp')
        );
    }

    public function testTrailingSlashesOfTheBaseUrlAreIgnored(): void
    {
        $resolver = new ConfiguredAvatarUrlResolver('https://cdn.example.test/avatars//');

        $this->assertSame(
            'https://cdn.example.test/avatars/k.webp',
            $resolver->resolve('k.webp')
        );
    }
}
