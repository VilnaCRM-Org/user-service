<?php

declare(strict_types=1);

namespace App\Tests\Integration\Shared\Application\Normalizer;

use App\Tests\Integration\Shared\SharedIntegrationTestCase;
use App\User\Domain\Exception\DuplicateEmailException;
use GraphQL\Error\Error;
use Symfony\Component\Serializer\SerializerInterface;

final class DomainExceptionNormalizerIntegrationTest extends SharedIntegrationTestCase
{
    private SerializerInterface $serializer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->serializer = $this->container->get('serializer');
    }

    public function testDuplicateEmailYieldsStableCodeThroughTheRealChain(): void
    {
        $error = new Error(
            message: 'Internal',
            path: ['createUser'],
            previous: new DuplicateEmailException($this->faker->email())
        );

        $normalized = $this->serializer->normalize($error, 'graphql');

        $this->assertSame(
            DuplicateEmailException::ERROR_CODE,
            $normalized['extensions']['code']
        );
        $this->assertSame(409, $normalized['extensions']['status']);
        $this->assertSame(['createUser'], $normalized['path']);
    }
}
