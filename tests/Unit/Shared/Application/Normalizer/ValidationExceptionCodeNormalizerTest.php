<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Normalizer;

use ApiPlatform\GraphQl\Serializer\Exception\ValidationExceptionNormalizer;
use ApiPlatform\Validator\Exception\ValidationException;
use App\Shared\Application\Normalizer\ValidationExceptionCodeNormalizer;
use App\Shared\Application\Validator\Constraint\UniqueEmail;
use App\Tests\Unit\UnitTestCase;
use GraphQL\Error\Error;
use Symfony\Component\Serializer\Normalizer\NormalizerInterface;
use Symfony\Component\Validator\Constraints\NotBlank;
use Symfony\Component\Validator\ConstraintViolation;
use Symfony\Component\Validator\ConstraintViolationInterface;
use Symfony\Component\Validator\ConstraintViolationList;

final class ValidationExceptionCodeNormalizerTest extends UnitTestCase
{
    private ValidationExceptionNormalizer $inner;
    private ValidationExceptionCodeNormalizer $normalizer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->inner = new ValidationExceptionNormalizer();
        $this->normalizer = new ValidationExceptionCodeNormalizer($this->inner);
    }

    public function testNormalizeAddsCodesAndKeepsViolations(): void
    {
        $normalized = $this->normalizer->normalize($this->createError());

        $this->assertSame(['createUser'], $normalized['path']);
        $this->assertSame(422, $normalized['extensions']['status']);
        $this->assertSame(
            'VALIDATION_FAILED',
            $normalized['extensions']['code']
        );
        $this->assertSame(
            [
                [
                    'path' => 'email',
                    'message' => 'taken',
                    'code' => 'EMAIL_ALREADY_REGISTERED',
                ],
                ['path' => 'initials', 'message' => 'blank'],
                ['path' => 'password', 'message' => 'no constraint'],
            ],
            $normalized['extensions']['violations']
        );
    }

    public function testSupportsAndTypesFollowInnerNormalizer(): void
    {
        $error = new Error(
            'x',
            previous: new ValidationException(new ConstraintViolationList())
        );

        $this->assertTrue($this->normalizer->supportsNormalization($error));
        $this->assertFalse(
            $this->normalizer->supportsNormalization(new Error('x'))
        );
        $this->assertSame(
            $this->inner->getSupportedTypes(null),
            $this->normalizer->getSupportedTypes(null)
        );
    }

    public function testCodesFollowTheViolationNotItsPosition(): void
    {
        $normalized = $this->normalizeWith(
            [
                ['path' => 'email', 'message' => 'taken'],
                ['path' => 'initials', 'message' => 'blank'],
            ],
            [
                $this->violation('initials', 'blank', new NotBlank()),
                $this->violation('email', 'taken', new UniqueEmail()),
            ]
        );

        $this->assertSame(
            [
                ['path' => 'email', 'message' => 'taken', 'code' => 'EMAIL_ALREADY_REGISTERED'],
                ['path' => 'initials', 'message' => 'blank'],
            ],
            $normalized['extensions']['violations']
        );
    }

    public function testSamePathWithDifferentMessageGetsNoCode(): void
    {
        $payload = [['path' => 'email', 'message' => 'invalid format']];

        $normalized = $this->normalizeWith(
            $payload,
            [$this->violation('email', 'taken', new UniqueEmail())]
        );

        $this->assertSame($payload, $normalized['extensions']['violations']);
    }

    public function testSameMessageOnAnotherPathGetsNoCode(): void
    {
        $normalized = $this->normalizeWith(
            [
                ['path' => 'email', 'message' => 'taken'],
                ['path' => 'other', 'message' => 'taken'],
            ],
            [$this->violation('email', 'taken', new UniqueEmail())]
        );

        $this->assertSame(
            [
                ['path' => 'email', 'message' => 'taken', 'code' => 'EMAIL_ALREADY_REGISTERED'],
                ['path' => 'other', 'message' => 'taken'],
            ],
            $normalized['extensions']['violations']
        );
    }

    public function testPathAndMessageBoundaryIsPartOfTheMatch(): void
    {
        $normalized = $this->normalizeWith(
            [
                ['path' => 'ab', 'message' => 'c'],
                ['path' => 'a', 'message' => 'bc'],
            ],
            [$this->violation('a', 'bc', new UniqueEmail())]
        );

        $this->assertSame(
            [
                ['path' => 'ab', 'message' => 'c'],
                ['path' => 'a', 'message' => 'bc', 'code' => 'EMAIL_ALREADY_REGISTERED'],
            ],
            $normalized['extensions']['violations']
        );
    }

    public function testSupportedTypesAreExactlyTheGraphQlError(): void
    {
        $expected = [Error::class => false];

        $this->assertSame($expected, $this->normalizer->getSupportedTypes(null));
        $this->assertSame($expected, $this->normalizer->getSupportedTypes('json'));
    }

    public function testForeignViolationImplementationGetsCodeFromItsConstraint(): void
    {
        $payload = [['path' => 'email', 'message' => 'taken']];
        $foreign = $this->createStub(ConstraintViolationInterface::class);
        $foreign->method('getPropertyPath')->willReturn('email');
        $foreign->method('getMessage')->willReturn(new class () implements \Stringable {
            #[\Override]
            public function __toString(): string
            {
                return 'taken';
            }
        });
        $foreign->method('getConstraint')->willReturn(new UniqueEmail());

        $normalized = $this->normalizeWith($payload, [$foreign]);

        $this->assertSame(
            [['path' => 'email', 'message' => 'taken', 'code' => 'EMAIL_ALREADY_REGISTERED']],
            $normalized['extensions']['violations']
        );
    }

    public function testStringableMessageKeptByTheRealInnerNormalizerGetsItsCode(): void
    {
        $foreign = $this->createStub(ConstraintViolationInterface::class);
        $foreign->method('getPropertyPath')->willReturn('email');
        $foreign->method('getMessage')->willReturn(new class () implements \Stringable {
            #[\Override]
            public function __toString(): string
            {
                return 'taken';
            }
        });
        $foreign->method('getConstraint')->willReturn(new UniqueEmail());

        $normalized = $this->normalizer->normalize(
            $this->createError(new ConstraintViolationList([$foreign]))
        );
        $violation = $normalized['extensions']['violations'][0];

        $this->assertSame('EMAIL_ALREADY_REGISTERED', $violation['code']);
        $this->assertSame('taken', (string) $violation['message']);
    }

    /**
     * @param array<int, array{path: string, message: string}> $payload
     * @param array<int, ConstraintViolationInterface> $violations
     *
     * @return array<array-key, array<array-key, array<array-key, string>|int|string>|string>
     */
    private function normalizeWith(array $payload, array $violations): array
    {
        $inner = $this->createMock(NormalizerInterface::class);
        $inner->method('normalize')
            ->willReturn(['extensions' => ['violations' => $payload]]);

        return (new ValidationExceptionCodeNormalizer($inner))
            ->normalize($this->createError(new ConstraintViolationList($violations)));
    }

    private function createError(?ConstraintViolationList $list = null): Error
    {
        $violations = $list ?? new ConstraintViolationList([
            $this->violation('email', 'taken', new UniqueEmail()),
            $this->violation('initials', 'blank', new NotBlank()),
            $this->violation('password', 'no constraint', null),
        ]);

        return new Error(
            message: 'Internal',
            path: ['createUser'],
            previous: new ValidationException($violations)
        );
    }

    private function violation(
        string $path,
        string $message,
        ?\Symfony\Component\Validator\Constraint $constraint
    ): ConstraintViolation {
        return new ConstraintViolation(
            $message,
            null,
            [],
            null,
            $path,
            null,
            null,
            null,
            $constraint
        );
    }
}
