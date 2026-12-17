<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Resolver\UserPatchPasswordResolver;

final class UserPatchPasswordResolverTest extends UnitTestCase
{
    private UserPatchPasswordResolver $passwordResolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->passwordResolver = new UserPatchPasswordResolver();
    }

    public function testPasswordResolverReturnsNullWhenNotProvided(): void
    {
        $this->assertNull(
            $this->passwordResolver->resolve($this->faker->password(), false)
        );
    }

    public function testPasswordResolverReturnsNullForNullCandidate(): void
    {
        $this->assertNull($this->passwordResolver->resolve(null, true));
    }

    public function testPasswordResolverTrimsValueWhenProvided(): void
    {
        $password = $this->faker->password();

        $this->assertSame(
            $password,
            $this->passwordResolver->resolve('  ' . $password . '  ', true)
        );
    }
}
